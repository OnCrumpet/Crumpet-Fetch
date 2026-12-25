- Once Flatpak has fetched everything, an install is told as `Stage::Installing`, not as
  a download that stands at 99%.
- An install that the system ended itself (`SIGKILL`) says so, and that memory usually ran
  out, in place of "it gave no reason".
