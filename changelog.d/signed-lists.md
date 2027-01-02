- `official` checks the signature of a maker's checksum list where the maker signs it with a
  key that stays: Debian's, Ubuntu's and Kali Linux's. A list whose signature is wrong is not
  used. `Torrent::signed` says that it was checked and right, and `official::known` finds
  out whether a torrent that came from elsewhere is one of a maker's own. `openpgp` is the
  part that checks.
