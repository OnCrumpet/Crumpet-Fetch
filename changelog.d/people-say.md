- What people say of an app: whether it can be used with just a TV's remote, and with a
  game controller (`works_with`). The counts come from one public list, fetched once a
  day; a client asks its person about the apps they have (`works_with::asked_on`) and
  posts the answer under their GitHub name (`works_with::send`). An app enough people say
  works on a TV or a handheld counts as one there (`AppSummary::suits_here`, `fit_here`).
- A sign-in to GitHub that can only post those answers
  (`crumpet_fetch_accounts::github_answers`), renewed by itself. [Not usable yet: its
  client id is still to come.]
