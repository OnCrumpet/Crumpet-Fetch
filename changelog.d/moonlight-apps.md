- Apps and games of another computer can be opened here. `servers::nearby` finds the person's
  computers on the home network and keeps them for every Crumpet app, and `servers::moonlight`
  asks Moonlight what one has ready and says what to run to open it here. Leaving it does not
  close it on the other computer.
- `servers::moonshine` sets Moonshine up on a Linux computer, as `servers::sunshine` does
  Sunshine: each app on a screen of its own that nobody sees. New devices can ask to be let in
  only while the person is adding one: it closes by itself after that, and with each start of
  the computer. What was changed for it is taken back when it is switched off. `servers::senders` says which of the two fits a computer.
- A device that was let in can be shut out again: `Host::devices` gives each with its id, and
  `Host::shut_out` removes it.
- `Host::set_up` of Sunshine turns down a computer where Moonshine runs, and the other way
  round: both use the same ports.
