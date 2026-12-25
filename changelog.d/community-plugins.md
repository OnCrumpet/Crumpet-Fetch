- Plugins people share on GitHub can be found: `Catalog::community_plugins` asks for the
  repositories filed under the topic `crumpet-plugin`, reads each one's
  `crumpet-plugin.json`, and gives a reason for every one it leaves out.
  `Catalog::look_at_plugin` says what one would add, how much of it is for this device and
  what to know first. They hold data only: a source of apps, or recipes that say how to
  find apps on their makers' websites (`docs/PLUGINS.md`).
- A list of recipes can be added like a list of apps. `recipe::from_outside` holds it to
  more than the shared ones: websites only, no name of an app there is a shared recipe for.
- A plugin can be a theme: nine colours for light pages, nine for dark, or both
  (`Plugin::theme`). `themes::Theme::read` refuses one whose text or outlines would be hard
  to see, and `crumpet-fetch plugin check` says which colours are too close.
- `SourceKind::group` says which group a source is listed in, and `SourceKind::ALL` names
  them all.
- `crumpet-fetch plugin` lists shared plugins, looks at one and checks your own.
- An added store or Flatpak store can be switched off and kept (`off`): it is left out of
  searches, while its apps still open by their link and are still updated.
