- `Catalog::add_ons` says of each add-on when it came out (`AppSummary::released`), whether
  it is still to come (`to_come`), what players think of it and, at GOG, what it is and how
  much is off its usual price. Steam's are asked for in one request where it was one each.
- `AppSummary::adds_to` names the game an add-on is for. A search that finds an add-on has
  its game before it, asked for where the search did not find it, and
  `addons::under_their_games` puts a list in that order. It is told what was `typed`: of a
  game that was not named, it keeps three of the add-ons that others made, and brings the game up only to one that is
  itself what was typed.
