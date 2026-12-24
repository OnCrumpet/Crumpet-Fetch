- Plugins people share on GitHub can be found: `Catalog::community_plugins` asks for the
  repositories filed under the topic `crumpet-plugin`, reads each one's
  `crumpet-plugin.json`, and gives a reason for every one it leaves out.
  `Catalog::look_at_plugin` says what one would add, how much of it is for this device and
  what to know first. They hold data only; the one kind so far is a source of apps
  (`docs/PLUGINS.md`).
- `SourceKind::group` says which group a source is listed in, and `SourceKind::ALL` names
  them all.
- `crumpet-fetch plugin` lists shared plugins, looks at one and checks your own.
- An added store or Flatpak store can be switched off and kept (`off`): it is left out of
  searches, while its apps still open by their link and are still updated.
