- A project on GitHub that publishes several apps for the same device, such as Ente's Auth
  and Photos or Bitwarden's app and its command, is found as those apps, each with its own
  name, page, versions and updates. Its id has the app after the project's:
  `github:ente/ente#auth` (`AppId::project` and `AppId::program` give the two parts). A
  project that has a release per system is still one app, and so is one whose files don't
  tell. The project's own id goes on working: an app installed under it gets its new id
  with its next update, as `Library::follow_rename` does for a renamed project.
