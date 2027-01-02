- **Crumpet OS can be installed beside the Linux you have**, without a USB stick.
  `crumpet_os` finds the newest release, checks it against Crumpet OS's own key
  (`openpgp::check_vouched`), and says whether this computer can take it, or what is in the
  way. The installer's `new_system` opens Crumpet OS's own installer with one password, says
  what can be done with each disk, and passes on what was chosen. Until Crumpet OS has a
  release that can do this, it is offered nowhere.
