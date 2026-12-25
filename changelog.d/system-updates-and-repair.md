- On Arch, Repair brings nothing in ahead of an update that could not go in: what lost
  its files is put back at the version it has, from pacman's cache or its repositories,
  or left and named ("Repaired, except for some packages."). Only a missing kernel is
  still brought in new. Where Repair stops, pacman's own reason is said.
- Repair on Arch also finds files that are there but damaged, by the sizes and checksums
  pacman keeps, settings aside. It may take a few minutes longer. Start-up images that
  are whole are not built again while files they are made from are still damaged.
- An emptied record of a package is written anew at the version the package has, held
  back or not, and is never lost: one that cannot be mended goes back to its place, as
  does one an earlier Repair left aside. A big package no longer takes minutes.
- An Arch update that pacman wrote down as failed is offered Repair. Repair, once done,
  adds a line to pacman's log that says so.
- A kernel or a module from the AUR, or built by hand, no longer ends every Arch update in
  an error and holds the other kernels up.
- "Your computer may not start" is no longer said on Manjaro, of unified images on `/efi`,
  beside an old modules folder that `kernel-modules-hook` keeps until the restart, or
  where the EFI disk is one the person may not read. The image of `linux-lts` no longer
  counts as that of `linux`.
- Pacman's lists for a check without `checkupdates` are kept in the person's own cache
  folder. Turning on multilib leaves pacman's settings readable whatever the umask is.
- The system's own archive (Ubuntu's, Debian's, Mint's) is never offered to be switched
  off when it cannot be read, and `os::switch_off_source` refuses it. Of an added source
  only the part that failed is switched off, with a note in its file.
- `os::refresh_lists` answers with an error where apt fetched only some of its lists or
  none, and fetches zypper's too. `Check::lists_fetched` has the age of zypper's and
  apk's lists.
- On openSUSE and Alpine the kernel in use and the only one there is cannot be
  uninstalled, nor what Alpine and postmarketOS need to start.
