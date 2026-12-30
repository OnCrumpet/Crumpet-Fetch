- "Can my computer run it?": `Catalog::needs` gives what a Steam game asks of a computer,
  `computer::Computer::here` reads this one, and `Needs::on` compares the two line by line, with
  an answer over all. Where something that matters cannot be told, it says so and names it.
- `AppDetails::marks` lists what Steam ticks off on a game's page: accessibility, sound, HDR,
  PlayStation controllers, Family Sharing and Remote Play Together, in plain words.
- `crumpet-fetch show` prints both.
- `computer::Answer::said` puts the answer over all in words, the same in every app, and
  `Catalog::marks` reads a game's marks alone, for an app that has the rest already.
- `marks::grouped` puts a game's marks under the words over each group, and
  `computer::Computer::with_most_room` reads this computer where a game can go to several folders.
