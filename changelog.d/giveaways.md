- `Catalog::giveaways` lists the games Epic and Steam give away right now, to keep: each with
  its usual price and until when it lasts (`giveaways::Giveaway`). Epic's are no longer a row
  among `Catalog::collections` ("Free on Epic right now"), which held Epic's own alone.
- `giveaways::next_look` says when to look again: in an hour at most, and sooner where one of them
  ends or has a whole hour less left.
