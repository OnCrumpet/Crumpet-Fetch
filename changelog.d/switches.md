- `switches::Switches` holds what is switched on and off on this device (sources, the
  places asked about an app, Windows and Android apps on Linux) in one file beside the shared
  library, `switches.json`, which every Crumpet app goes by. Until one has written it, what
  Crumpet Market's own settings say counts.
- The `crumpet-fetch` command goes by it: a source or a place that is switched off there is
  not asked by the command either. Windows and Android apps it still offers by its own settings.
- An assistant that uses the `crumpet-fetch` command goes by the switches at every question,
  and not only by what they said when it started. (An app it names by its id is still shown,
  as `show` does.)
