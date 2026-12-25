# Making a plugin

A plugin adds something to Crumpet Market. Anyone can make one and share it on GitHub, and
nobody has to be asked. It is one small file in a public repository.

There are two kinds so far. Themes are planned, and are not read yet.

- a **source**: somewhere apps come from
- **recipes**: how to find apps on their makers' own websites

A plugin holds data only. It can't contain a program, a script or anything else that runs.

## 1. Have something to add

### A source

A source plugin points at one of these:

- a list of apps, one JSON file ([OWN-SOURCES.md](OWN-SOURCES.md)), which may sit in the same repository
- a signed Crumpet store ([STORES.md](STORES.md))
- a Flatpak store, by its `.flatpakrepo` address
- an Android app repository in F-Droid's format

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
- has the name or the id of an app there is a shared recipe for, and another website
- can't be read, or needs a newer version

A website that leads on to such an address isn't followed there. If a package sets up a
software source, the person is asked when it is installed, whatever `adds_source` says. The
apps are listed under your plugin's name, and never take the place of a shared recipe's.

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
| `type` | `source` or `recipes` |
| `name` | Up to 60 letters. Not the name of a source Crumpet Market already has, and without "Crumpet" in it |
| `summary` | A line or two on what it is, up to 300 letters |
| `source` | Where the list, store or file of recipes is: a file in this repository, or an `https://` address |
| `key` | Optional, for a source. The fingerprint of a signed store's key. A store with another key is then refused |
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

Sign the list if you can ([STORES.md](STORES.md)). Then somebody who gets into your GitHub
account can't change what people already use.

## Why one is not shown

Every plugin that is left out is listed with its reason. It may be:

- without a `crumpet-plugin.json` that can be read
- of a kind, or in a format, that needs a newer version
- for other systems than the person's
- named like a source Crumpet Market already has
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
what is on it. It is public, so anyone can see what is on it and object.
