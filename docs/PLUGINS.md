# Making a plugin

A plugin adds something to Crumpet Market. Anyone can make one and share it on GitHub, and
nobody has to be asked. It is one small file in a public repository.

There is one kind so far, a **source**: somewhere apps come from. Recipes and themes are
planned, and are not read yet.

A plugin holds data only. It can't contain a program, a script or anything else that runs.

## 1. Have something to add

A source plugin points at one of these:

- a list of apps, one JSON file ([OWN-SOURCES.md](OWN-SOURCES.md)), which may sit in the same repository
- a signed Crumpet store ([STORES.md](STORES.md))
- a Flatpak store, by its `.flatpakrepo` address
- an Android app repository in F-Droid's format

Only share apps you have the right to share.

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
| `type` | `source` |
| `name` | Up to 60 letters. Not the name of a source Crumpet Market already has, and without "Crumpet" in it |
| `summary` | A line or two on what it is, up to 300 letters |
| `source` | Where the list or store is: a file in this repository, or an `https://` address |
| `key` | Optional. The fingerprint of a signed store's key. A store with another key is then refused |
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
