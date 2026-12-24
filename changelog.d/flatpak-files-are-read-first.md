- A downloaded Flatpak file is read before Flatpak is given it. One that goes by the name
  of an app already on the device, and is not a new version of what the library's entry
  holds, is not installed: `told::Action::AllowReplacing` names that app, for a client to
  ask, and `install::may_replace` passes on the yes. `install::holds` says what an entry
  has (`InstalledApp::flatpak`); without it every new version is asked about. Code that
  matches every `told::Action` needs a case for it.
- Such a file is installed as an app only, never as a runtime, and without the sources
  it names: later versions come through the client, not through `flatpak update`. An app
  installed from a file before keeps the address it had.
- Flathub's apps are never installed from a source of the person's own that is called
  `flathub` and points somewhere else. The system's Flathub is used, or the person is told.
- Installing from Flathub works and shows how far it has got in every language: Flatpak's
  own messages, which are read for both, are asked for untranslated.
- `crumpet-fetch remove` takes off the person's own copy of an app that came from a
  Flatpak file, where there is another for everyone.
