# Making a plugin

A plugin adds something to Crumpet Market. Anyone can make one and share it on GitHub, and
nobody has to be asked. It is one small file in a public repository.

There are three kinds.

- a **source**: somewhere apps come from
- **recipes**: how to find apps on their makers' own websites
- a **theme**: other colours

A plugin holds data only. It can't contain a program, a script or anything else that runs.

## 1. Have something to add

### A source

A source plugin points at one of these:

- a list of apps, one JSON file ([OWN-SOURCES.md](OWN-SOURCES.md)), which may sit in the same repository
- a signed Crumpet store ([STORES.md](STORES.md))
- a Flatpak store, by its `.flatpakrepo` address
- an Android app repository in F-Droid's format

Everything it names has to be on a website, over `https://` and without a port number: the
list, the files, the pictures, the page to buy an app at, and whatever a signed store answers
itself (its search, its reviews). Anything at an address on a home network, or at
`api.github.com`, where the person's own sign-in would go along, is left out. That goes for
where an address leads on to as well. (A Flatpak store or an Android repository, once the
person has added it, is read like any other they add.)

Only share apps you have the right to share.

### Recipes

A recipe says which website an app is on, and how to find its newest version there
([RECIPES.md](RECIPES.md) has the form). It holds no copy of the app. Put them in one file:

```json
{ "format": 2, "recipes": [ { "id": "tide", "name": "Tide", "…": "…" } ] }
```

`crumpet-fetch recipe index <folder>` makes that file from a folder of recipes.

A recipe for an app many people would want is better sent to the
[shared recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes): everybody gets those,
somebody reads each one first, and each is tried every day. A plugin's recipes have none of
that, so they may do less. One is left out, with the reason shown, when it:

- names anything other than a website: a number such as `192.168.1.1`, a name on a home
  network, or `api.github.com`, where the person's own sign-in would go along
- has the name or the id of an app there is a shared recipe for, also one that was shared
  later, or a name that looks like it
- can't be read, or needs a newer version

If a website leads on to an address that isn't a website, it isn't followed there. If a
package sets up a software source, the person is asked when it is installed, whatever
`adds_source` says. The apps are listed under your plugin's name, and never take the place of
a shared recipe's. One file can have up to 1000 recipes.

### A theme

Nine colours for light pages, nine for dark ones, or both, written in the plugin's own file:

```json
{
  "format": 1,
  "type": "theme",
  "name": "Plain ink",
  "summary": "Black, white and one accent.",
  "dark": {
    "page": "#000000", "card": "#121212", "raised": "#1f1f1f",
    "line": "#303030", "outline": "#808080",
    "text": "#f5f5f5", "quiet-text": "#b0b0b0",
    "accent": "#e0a8ff", "on-accent": "#1c0028"
  }
}
```

| Colour | |
|---|---|
| `page`, `card`, `raised` | Behind everything, a card on it, and what is set apart on a card |
| `line` | Between things |
| `outline` | Around what can be typed in or switched |
| `text`, `quiet-text` | Words, and small print |
| `accent`, `on-accent` | The main button and what is chosen, and the words on that button |

All nine are needed for each side. A TV is always dark, so a theme with only light colours
changes nothing there. The colours that carry a meaning stay Crumpet Market's own: good,
careful, wrong, the ring around what is chosen, and one for each source.

**A theme that is hard to read is hidden.** Words need 4.5 to 1 against everything they are
drawn on, and outlines 3 to 1, as the
[Web Content Accessibility Guidelines](https://www.w3.org/TR/WCAG22/#contrast-minimum) ask.
`crumpet-fetch plugin check` measures all of it and names each pair that is too close.

Somebody who uses your theme keeps the colours as they were when they added it.

## 2. Write `crumpet-plugin.json`

Put it at the top of the repository:

```json
{
  "format": 1,
  "type": "source",
  "name": "Workshop tools",
  "summary": "Tools for the workbench and the 3D printer.",
  "source": "apps.json"
}
```

| Field | |
|---|---|
| `format` | `1` |
| `type` | `source`, `recipes` or `theme` |
| `name` | Up to 60 letters. Not the name of a source Crumpet Market already has, and without "Crumpet" in it |
| `summary` | A line or two on what it is, up to 300 letters |
| `source` | Not for a theme. Where the list, store or file of recipes is: a file in this repository, or an `https://` address |
| `key` | Optional, for a source. The fingerprint of a signed store's key. A store with another key is then refused. For an Android repository, its own fingerprint |
| `systems` | Optional. What there are apps for: `linux`, `windows`, `macos`, `android`, `ios`. Left out: any |
| `fetch` | Optional. The versions of Crumpet Fetch it is for, such as `>=0.11.0` ([VERSIONING.md](VERSIONING.md)) |

Check it before you publish:

```sh
crumpet-fetch plugin check crumpet-plugin.json
```

## 3. Give the repository the topic `crumpet-plugin`

On the repository's page on GitHub, open the settings beside **About** and add the topic
([how](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/classifying-your-repository-with-topics)).
Crumpet Market asks GitHub for that topic when somebody opens **Plugins, Community**. The
file is read from the repository's default branch. A new plugin can take a while to appear.

To look at yours the way others will: `crumpet-fetch plugin look owner/repository`.

## What people see

Your GitHub name, how long the repository has been there, when it last changed, how many of
the apps are for their device, whether the list is signed, and that nobody has checked it.
For recipes, also the websites they name, and each recipe that is left out.

A plugin stays the kind it was. If a list of apps turns into a list of recipes, or the other
way round, it is no longer read, and people are told to add the plugin again.

Sign the list if you can ([STORES.md](STORES.md)). Then somebody who gets into your GitHub
account can't change what people already use.

## Why one is not shown

Every plugin that is left out is listed with its reason. It may be:

- without a `crumpet-plugin.json` that can be read
- of a kind, or in a format, that needs a newer version
- for other systems than the person's
- named like a source Crumpet Market already has
- a theme that is hard to read, or has a colour missing
- on the list of reported plugins

## The list of reported plugins

`reported-plugins.json`, in
[OnCrumpet/Crumpet-Fetch-Recipes](https://github.com/OnCrumpet/Crumpet-Fetch-Recipes),
names plugins that were reported and found to be harmful, to pretend to be somebody else, or
to share what they have no right to:

```json
{ "format": 1, "plugins": [ { "id": "owner/repository", "why": "harmful" } ] }
```

`why` is `harmful`, `pretends` or `rights`. An `id` of `owner/*` stands for everything of
that owner's. Crumpet Market reads the list together with the plugins, and doesn't show or add
what is on it, whether somebody finds the plugin or gives an address in its repository. Where
the list can't be read, it says so. A copy kept at another website isn't recognised. The list
is public, so anyone can see what is on it and object.
