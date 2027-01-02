- `taste` keeps what the person likes, hides and looks at in one file beside the shared
  library, for every Crumpet app on the device. It is sent to nobody, off until a client
  says otherwise, and can be changed, paused, forgotten one by one or deleted whole.
- The day's picks can go by it (`picks::From::taste`) and say so (`Why::Liked`, `Played`,
  `Wanted`, `Looked`). `Pick::strong` marks one the person likely wants. With `None` they
  are as before.
