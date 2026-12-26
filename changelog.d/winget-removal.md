- On Windows, a winget app is uninstalled from winget's own list, as it is installed.
  Asked of every list, winget did nothing until the person had agreed to the Microsoft
  Store's terms. Afterwards winget is asked whether the app has gone.
- `install::remove_with` answers `Error::NotFound` where winget has nothing by that name
  or is not there. `install::msi::unless_listed` then asks Windows' own list, and says so
  where the app is still installed.
- Saying no to Windows' question about a removal answers `Error::Cancelled`; it was told as
  "Not installed: Windows' permission wasn't given."
