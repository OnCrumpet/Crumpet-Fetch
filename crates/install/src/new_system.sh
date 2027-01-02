# Opens Crumpet OS's installer and passes requests on to it, as root. See new_system.rs, which
# starts this with `sh -c`, in mounts of its own that nobody else sees and that go when it ends.
#
# $1: the file, as it was fetched  $2: how large it is unpacked  $3: the SHA-256 it has then
#
# It says what it does in lines of JSON, and takes one request in each line of its input: what is
# asked ("look", "put", "next" or "back"), a space, and the installer's own JSON. Never as an
# argument, which everyone on this computer could read: a passphrase can be in it.
set -u
# (Whatever starts this could take the variables below for its own, as newer versions of
# systemd-run do. Half of it would be gone then, and the rest runs as root.)
[ "${0}" = crumpet ] || { echo '{"failed":"open"}'; exit 1; }
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
packed=$1 unpacked=$2 sum=$3
: "${state_in:=/run/crumpet-new-system}" "${room:=/var/tmp}" "${rules:=/run/udev/rules.d}"
place='' disk='' working='' telling='' summing='' hidden=''

say() { printf '%s\n' "$1"; }
fail() { say "{\"failed\":\"$1\"}"; exit 1; }
leave() {
  [ -z "$telling" ] || kill "$telling" 2>/dev/null
  # (The last of a row of programs: the others end with it.)
  [ -z "$working" ] || kill "$working" 2>/dev/null
  [ -z "$summing" ] || kill "$summing" 2>/dev/null
  [ -z "$disk" ] || losetup --detach "$disk" 2>/dev/null
  [ -z "$hidden" ] || { rm -f -- "$hidden"; udevadm control --reload 2>/dev/null; }
  # (Three files that this put there, and the folder it made for them.)
  [ -z "$place" ] || {
    rm -f -- "${place:?}/system" "${place:?}/passing" "${place:?}/sum"
    rmdir -- "${place:?}"
  }
}
trap leave EXIT
trap 'exit 1' HUP INT TERM PIPE

# One at a time. Whoever installs holds this, also once nobody listens any more.
umask 022
mkdir -p "$state_in" || fail room
exec 9> "$state_in/lock" || fail room
# (The store asks whether it is held, for an instant. No helper below gets it: one that
# outlived this would keep it.)
flock --timeout 2 9 || fail busy
# One that was ended by force did not say so, and would seem to go on now that this is held.
case $(cat "$state_in/state" 2>/dev/null) in
  '' | *'"ended"'*) ;;
  *) printf '{"ended":-1}\n' >> "$state_in/state" ;;
esac

# What is in the file runs as root. So it is unpacked where only root can write, and looked at there.
umask 077
place=$(mktemp -d "$room/crumpet-new-system.XXXXXX") || fail room
mkfifo "$place/passing" || fail room
sha256sum < "$place/passing" > "$place/sum" 9>&- &
summing=$!
me=$$
(
  trap '' PIPE
  trap - EXIT
  while sleep 1; do
    # (Nobody listens any more: the store was closed, or the person went away.)
    say "{\"unpacked\":$(stat -c %s "$place/system" 2>/dev/null || echo 0)}" 2>/dev/null || { kill "$me"; exit; }
  done
) 9>&- &
telling=$!
xz --decompress --stdout -- "$packed" 2>/dev/null 9>&- | head -c $((unpacked + 1)) 9>&- |
  tee "$place/passing" > "$place/system" 2>/dev/null 9>&- &
working=$!
wait "$working" || { working=''; fail room; }
working=''
wait "$summing"
summing=''
kill "$telling" 2>/dev/null
telling=''
found=$(cat "$place/sum")
[ "${found%% *}" = "$sum" ] && [ "$(stat -c %s "$place/system")" = "$unpacked" ] || fail differs

# Or the desktop says that a disk was plugged in, and offers to open it.
hidden=$rules/90-crumpet-new-system.rules
{
  mkdir -p "$rules"
  printf '%s\n' 'KERNEL=="loop*", ENV{ID_PART_ENTRY_NAME}=="crumpet-stick", ENV{UDISKS_IGNORE}="1"' > "$hidden"
  udevadm control --reload
} 2>/dev/null
disk=$(losetup --find --show --partscan --read-only "$place/system") || fail open
# (It stays as long as it is used, and nothing is left if this is ended in whatever way.)
rm -f -- "${place:?}/system"
udevadm settle
system=$(lsblk -nrpo NAME,PARTLABEL "$disk" | awk '$2 == "crumpet-stick" { print $1 }')
[ -n "$system" ] || fail open
root=$state_in/system
mkdir -p "$root" && mount -t erofs -o ro "$system" "$root" || fail open
for one in dev proc sys run; do mount --rbind "/$one" "$root/$one" || fail open; done
mount -t tmpfs tmpfs "$root/tmp" && mount -t tmpfs tmpfs "$root/var" || fail open

# What keeps the computer from sleeping or switching off half way, where there is such a thing.
if [ -z "${awake+set}" ]; then
  awake='systemd-inhibit --what=shutdown:sleep:idle --who=Crumpet --why=Installing --mode=block'
  $awake true 2>/dev/null || awake=''
fi
ask() { # REQUEST [PROGRAM ...]
  request=$1
  shift
  # (The installer ends a helper of its own with a signal, which would not be heard if it
  # was ignored here. What does something at it here has it back in there. In a session of its
  # own, no signal for the programs around this reaches it. Without SYSTEMD_IGNORE_CHROOT,
  # systemd's programs do nothing in there.)
  printf '%s\n' "$request" | (
    trap : TERM
    setsid --wait "$@" chroot "$root" /usr/bin/env -i PATH=/usr/bin LANG=C.UTF-8 SYSTEMD_IGNORE_CHROOT=1 /usr/lib/crumpet-os/installer
  )
}

say '{"ready":true}'
while IFS= read -r line; do
  case $line in
    "look "*) ask "${line#look }" 2>/dev/null ;;
    "put "* | "next "* | "back "*)
      # From here on it goes on to the end, whatever becomes of who asked.
      trap '' HUP INT TERM PIPE
      # Everyone may read how far it is, so that the store can say so when it is opened again.
      (umask 022 && printf '{"doing":"%s"}\n' "${line%% *}" > "$state_in/state.new" && mv -f "$state_in/state.new" "$state_in/state")
      say '{"working":true}' 2>/dev/null
      # shellcheck disable=SC2086
      ask "${line#* }" $awake >> "$state_in/state" 2>/dev/null
      printf '{"ended":%s}\n' "$?" >> "$state_in/state"
      trap 'exit 1' HUP INT TERM PIPE ;;
  esac
  line='' request=''
  say '{"answered":true}'
done
