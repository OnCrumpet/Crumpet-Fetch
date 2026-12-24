- While another program works on an Arch system's packages (pacman, PackageKit for
  Discover, Manjaro's pamac), `os::check` says that an update is being installed and
  offers no `Repair` and no restart. Repair and the update run as root look who has
  pacman's lock open, and leave it and everything else alone (code 78) while somebody
  does. One of these programs sitting idle holds nothing up.
- What pacman's `IgnorePkg` and `IgnoreGroup` hold back stays at its version in the
  update and in Repair, kernels and drivers included. A kernel and the modules that
  belong to it wait together; the log says so, and `Check::held` names them.
