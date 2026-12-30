- `retro::facts` says what is known of a game for an older console or computer: its kind,
  maker, year and players, by system and name, from libretro-database (CC BY-SA 4.0).
- `retro::look_at_all` also finds games for the PlayStation 2 and 3, Wii U, 3DS, Xbox,
  SuperGrafx, MS-DOS, ScummVM and arcade machines, among them games that are whole
  folders. `retro::look` finds what it did.
- `retro::starts::Here` answers for each of the person's own games what starts it, or what
  is missing and which program to install for it. Besides RetroArch it knows Dolphin,
  PCSX2, RPCS3, PPSSPP, melonDS, Azahar, Cemu, xemu, Flycast, ScummVM, DOSBox Staging,
  MAME, mGBA, ares, Mesen, and DuckStation where it is already installed.
- `starts::Here::choices` lists the programs that could start a game in one order, whichever is
  chosen.
- `retro::places` begins at the drives' letters on Windows, and in /Volumes on a Mac.
- `retro::kept::Kept` keeps the folders of the person's own games, and which program
  they chose, in one file for every Crumpet app.
- RetroArch is found on Windows and macOS too. A core that is missing is named from those
  under a free licence (`NoCore::core` is new); others are used where they are.
- `open_engines::of` names the free programs that play a game owned at Steam or GOG with
  its own files, such as OpenMW.
