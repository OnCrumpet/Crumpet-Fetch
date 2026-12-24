- An update of a Windows program on Linux keeps the Windows it has, with its settings
  and everything saved in it, whatever the new version's file is called. It goes only
  when the person removes the app.
- After an update in place, or an install tried again, a Windows program is what
  starts, not its installer, and an `.msi` that was put over an older version no longer
  counts as failed.
- Each Windows program has a folder of its own, named after the app. Programs that are
  installed already stay where they are. Where two were set up in one folder, removing
  one leaves the folder to the other.
- A GOG game that was removed and is installed again gets its saves back from GOG's
  cloud, or the person is asked where the two sides differ: what was last agreed with
  the cloud is now kept in the game's folder and goes with it.
- For clients: `install::execute_for` takes which app an install is for (`ForApp`: its id
  and the library's entry) and is what finds a Windows program its folder; the other
  `execute` functions go by the address, and an update through them may start in an empty
  Windows. `install::remove_app` removes what was placed for an app, in place of
  `remove_placed`. `winrun::folder_for_app` says which folder is an app's, and
  `winrun::chosen_recipe` which run recipe was chosen for it. `winrun::folder_for` is for
  GOG's games: for other addresses its folders have new names.
