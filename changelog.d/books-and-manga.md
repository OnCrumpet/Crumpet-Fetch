- `crumpet_fetch::books`: books, audiobooks, manga and webcomics. The most read of each,
  search, and a page per title with where it can be opened, in the person's language first.
  Manga and webcomics come from MangaUpdates and lead only to official translations;
  audiobooks from LibriVox; books from a list of the 4,000 most kept at Open Library,
  Project Gutenberg and, with the person's own key, Hardcover. New episodes at WEBTOON come
  from its own feeds, for the series the person follows.
- `books::shelf` and `crumpet_fetch_accounts::book_server`: what the person has on their own
  Audiobookshelf, Kavita, Komga, or any server with an OPDS catalogue (Calibre-Web, Calibre).
  `books::opds` also reads what Standard Ebooks and Kiwix have for everyone.
- `crumpet-fetch books` shows all of it in a terminal.
