- Add-ons for apps have pages of their own: `SourceKind::Extensions` ("App add-ons") has
  extensions for VSCodium and Arch's Code - OSS from Open VSX, for Blender from its own site,
  for Kodi from its own list, and for GNOME from its own site. `Catalog::community_add_ons`
  lists them for the app. A search finds them where it names the app ("vscodium python") or
  where the app is on the device, with the app before them. Otherwise none of these sites
  is asked.
- `crumpet_fetch_install::extensions` installs them and takes them out again.
  `Catalog::extension` tells what to install (its `here` is that of `add_on_package`), and
  `extensions::copies` in which copy of the app. The app does the work itself and is asked
  afterwards whether the add-on is there.
  Kodi and GNOME ask the person themselves, and Kodi removes its add-ons only in Kodi.
- `Action::Extension` and `Format::Extension` are new: a program that matches on either has
  one more case.
