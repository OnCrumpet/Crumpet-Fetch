#!/usr/bin/env python3
"""Make crates/fetch/data/alternatives.json: which free apps can stand in for a well-known one.

Two lists say so, both kept by people who tried the apps:

* switching.software (https://codeberg.org/switching.software/switching.software), under
  CC BY-SA 4.0: a page for each app people want to leave, with the apps to go to in the
  order it recommends them. Its logos are not under that licence and are not taken.
* Awesome Privacy (https://github.com/Lissy93/awesome-privacy), CC0: sections of apps,
  each with the names of what they are an alternative to.

What is made from them is under CC BY-SA 4.0 too: the file says so, and
crates/fetch/data/NOTICES.md and SOURCES.md credit both.

Neither has the ids an app goes by at the places Crumpet Fetch knows, so those are kept
here by hand (`APPS`), and only an app that has some is taken. An app that essentials.json
or alike.json has already gets its ids from there.

    python3 scripts/alternatives.py <switching.software's folder> <awesome-privacy.yml>
"""
import datetime
import json
import os
import re
import sys

import yaml

DATA = os.path.join(os.path.dirname(__file__), "..", "crates", "fetch", "data")
OUT = os.path.join(DATA, "alternatives.json")

# Apps to go to: the name either list has for one, what it is called here where that is
# another, and its ids, best first (none: those essentials.json or alike.json has). What an
# app is, its own source says.
# Every id was looked up on 2026-12-29 at the place it is for.
APPS = {
    "Actual": ("Actual Budget", ["flathub:com.actualbudget.actual", "winget:ActualBudget.ActualBudget", "brew:actual"]),
    "Aegis": ("Aegis Authenticator", ["fdroid:com.beemdevelopment.aegis"]),
    "AntennaPod": (None, ["fdroid:de.danoeh.antennapod"]),
    "Audacity": (None, []),
    "Authenticator GNOME": ("Authenticator", ["flathub:com.belmoussaoui.Authenticator"]),
    "Bitwarden": (None, []),
    "Blender": (None, []),
    "Brave Browser": ("Brave", []),
    "CoMaps": (None, ["flathub:app.comaps.comaps", "fdroid:app.comaps.fdroid"]),
    "Collabora Office": (None, ["flathub:com.collaboraoffice.Office"]),
    "Cryptomator": (None, ["flathub:org.cryptomator.Cryptomator", "winget:Cryptomator.Cryptomator", "brew:cryptomator"]),
    "DarkTable": ("darktable", []),
    "Delta Chat": (None, ["flathub:chat.delta.desktop", "winget:DeltaChat.DeltaChat", "brew:deltachat", "fdroid:com.b44t.messenger"]),
    "DuckDuckGo": (None, ["fdroid:com.duckduckgo.mobile.android", "web:duckduckgo.com"]),
    "Element": (None, []),
    "Element / Matrix": ("Element", []),
    "Ente Auth": (None, ["flathub:io.ente.auth", "winget:ente-io.auth-desktop", "brew:ente-auth", "fdroid:io.ente.auth"]),
    "Ente Photos": (None, ["flathub:io.ente.photos", "winget:ente-io.photos-desktop", "brew:ente"]),
    "FairEmail": (None, ["fdroid:eu.faircode.email"]),
    "Firefox": (None, []),
    "FlowBlade": ("Flowblade", ["flathub:io.github.jliljebl.Flowblade"]),
    "Flowblade": (None, ["flathub:io.github.jliljebl.Flowblade"]),
    "Fossify Calendar": (None, ["fdroid:org.fossify.calendar"]),
    "Friction": (None, ["flathub:graphics.friction.Friction", "github:friction2d/friction"]),
    "GNU Image Manipulation Program (GIMP)": ("GIMP", []),
    "Gimp": ("GIMP", []),
    "GnuCash": (None, ["flathub:org.gnucash.GnuCash", "winget:GnuCash.GnuCash", "brew:gnucash"]),
    "Heroic Games Launcher": (None, []),
    "IVPN": (None, ["winget:IVPN.IVPN", "brew:ivpn", "fdroid:net.ivpn.client"]),
    "Immich": (None, ["fdroid:app.alextran.immich"]),
    "InkScape": ("Inkscape", []),
    "Inkscape": (None, []),
    "Itch.io": ("itch.io", []),
    "Jami": (None, ["flathub:net.jami.Jami", "winget:SFLinux.Jami", "brew:jami", "fdroid:cx.ring"]),
    "Jellyfin": (None, []),
    "Jitsi": ("Jitsi Meet", []),
    "Jitsi Meet": (None, []),
    "Joplin": (None, []),
    "K-9 Mail": (None, ["fdroid:com.fsck.k9"]),
    "Kdenlive": (None, []),
    "KeePass": (None, []),
    "Krita": (None, []),
    "Lemmy": ("Jerboa for Lemmy", ["fdroid:com.jerboa"]),
    "LibreOffice": (None, []),
    "LibreWolf": (None, []),
    "Logseq": (None, []),
    "Luanti": (None, ["flathub:org.luanti.luanti", "brew:luanti", "fdroid:net.minetest.minetest"]),
    "Mastodon": (None, ["fdroid:org.joinmastodon.android", "web:joinmastodon.org"]),
    "Mattermost": (None, ["flathub:com.mattermost.Desktop", "winget:Mattermost.MattermostDesktop", "brew:mattermost"]),
    "Mozilla Thunderbird": ("Thunderbird", []),
    "Mullvad": ("Mullvad VPN", []),
    "Mullvad Browser": (None, []),
    "Mumble": (None, ["flathub:info.mumble.Mumble", "winget:Mumble.Mumble.Client", "brew:mumble", "fdroid:se.lublin.mumla"]),
    "NextCloud": ("Nextcloud", []),
    "Nextcloud": (None, []),
    "OBS Studio": (None, []),
    "Okular": (None, []),
    "OnionShare": (None, ["flathub:org.onionshare.OnionShare", "winget:OnionShare.OnionShare", "brew:onionshare"]),
    "OpenShot": (None, []),
    "OpenStreetMap-based mobile apps": ("OsmAnd", ["fdroid:net.osmand.plus"]),
    "PeerTube": (None, ["fdroid:org.framasoft.peertube", "web:joinpeertube.org"]),
    "Proton Authenticator": (None, ["flathub:me.proton.Authenticator", "winget:Proton.ProtonAuthenticator"]),
    "Proton Drive": (None, ["winget:Proton.ProtonDrive", "brew:proton-drive"]),
    "ProtonMail": ("Proton Mail", []),
    "ProtonPass": ("Proton Pass", []),
    "ProtonVPN": ("Proton VPN", []),
    "RSS - Really Simple Syndication": ("Feeder", ["fdroid:com.nononsenseapps.feeder"]),
    "RawTherapee": (None, ["flathub:com.rawtherapee.RawTherapee", "winget:RawTherapee.RawTherapee", "brew:rawtherapee"]),
    "Rocket.Chat": (None, ["flathub:chat.rocket.RocketChat", "winget:RocketChat.RocketChat", "brew:rocket-chat"]),
    "Scribus": (None, ["flathub:net.scribus.Scribus", "winget:Scribus.Scribus", "brew:scribus"]),
    "ShareX": (None, []),
    "Shotcut": (None, []),
    "Signal": (None, []),
    "SimpleX": ("SimpleX Chat", ["flathub:chat.simplex.simplex", "brew:simplex", "fdroid:chat.simplex.app"]),
    "Snikket": (None, ["fdroid:org.snikket.android"]),
    "Standard Notes": (None, ["flathub:org.standardnotes.standardnotes", "winget:StandardNotes.StandardNotes", "brew:standard-notes", "fdroid:com.standardnotes"]),
    "Super Productivity": (None, ["flathub:com.super_productivity.SuperProductivity", "winget:JohannesMillan.superProductivity", "brew:super-productivity", "fdroid:com.superproductivity.superproductivity"]),
    "Syncthing": (None, ["winget:Syncthing.Syncthing", "brew:syncthing-app", "pacman:syncthing", "apt:syncthing", "dnf:syncthing"]),
    "Thunderbird": (None, []),
    "Tor Browser": (None, []),
    "Tuta": ("Tuta Mail", ["fdroid:de.tutao.tutanota", "winget:Tutanota.Tutanota", "brew:tuta-mail"]),
    "VLC Media Player": ("VLC", []),
    "VeraCrypt": (None, ["winget:IDRIX.VeraCrypt", "brew:veracrypt"]),
    "Vikunja": (None, ["flathub:io.vikunja.Vikunja"]),
    "Wallabag": ("wallabag", ["fdroid:fr.gaulupeau.apps.InThePoche"]),
    "Wings3D": ("Wings 3D", ["flathub:com.wings3d.WINGS"]),
    "Windscribe": (None, ["winget:Windscribe.Windscribe", "brew:windscribe"]),
    "XMPP": ("Conversations", ["fdroid:eu.siacs.conversations"]),
    "Xournal++": (None, []),
    "Zotero": (None, ["flathub:org.zotero.Zotero", "winget:DigitalScholar.Zotero", "brew:zotero"]),
    "Zulip": (None, ["flathub:org.zulip.Zulip", "winget:Zulip.Zulip", "brew:zulip", "fdroid:com.zulipmobile"]),
}

# Awesome Privacy's sections that are taken. The others name things that are no apps
# (credit cards, search engines), or apps that do another job than what they stand for.
SECTIONS = {
    "Password Managers", "2-Factor Authentication", "File Encryption", "Browsers", "Encrypted Messaging",
    "Encrypted Email", "Email Clients", "VOIP Clients", "Team Collaboration", "Virtual Private Networks",
    "Digital Notes", "Calendar", "Task Management", "Encrypted Cloud Storage", "File Drop",
    "Secure Conference Calls", "Maps & Navigation", "Office Suites", "Secure Budgeting", "Gaming", "Media Servers",
    "Video Players", "Photo Management", "Podcast Players", "Torrent Downloaders", "Image Editors", "Video Editors",
    "Audio Editors & Recorders", "Casting & Streaming", "Screenshot Tools", "3D Graphics",
}

# Apps people leave, where a list's name for one is not the app's own, or it goes by
# several. What is mapped to None is no app, or needs no alternative.
LEFT = {
    "amazon books": None, "macos": None, "windows": None, "change.org": None, "google recaptcha": None,
    "google fonts": None, "google analytics": None, "switching.software": None, "google play": None,
    "thunderbird": None, "firefox": None, "greenshot": None, "sharex": None, "qbittorrent": None, "transmission": None,
    "deluge": None, "blender": None, "veracrypt": None, "mplayer": None, "box": None, "ring": None, "line": ["LINE"],
    "bitlocker": None, "filevault": None, "origin": None, "google chat": None, "privacy badger": None,
    "adobe photoshop": ["Adobe Photoshop", "Photoshop"], "adobe premiere pro": ["Adobe Premiere Pro", "Premiere Pro"],
    "adobe lightroom": ["Adobe Lightroom", "Lightroom"], "adobe acrobat": ["Adobe Acrobat", "Adobe Acrobat Reader", "Acrobat Reader"],
    "adobe illustrator": ["Adobe Illustrator", "Illustrator"], "adobe indesign": ["Adobe InDesign", "InDesign"],
    "adobe after effects": ["Adobe After Effects", "After Effects"], "adobe audition": ["Adobe Audition"],
    "chrome": ["Google Chrome", "Chrome"], "google chrome": ["Google Chrome", "Chrome"],
    "edge": ["Microsoft Edge"], "opera": ["Opera"], "safari": ["Safari"],
    "whatsapp": ["WhatsApp", "WhatsApp Messenger", "WhatsApp Desktop"], "facebook messenger": ["Messenger", "Facebook Messenger"],
    "wechat": ["WeChat"], "telegram": ["Telegram", "Telegram Desktop"], "snapchat": ["Snapchat"],
    "viber": ["Viber", "Rakuten Viber Messenger"], "discord": ["Discord"], "gmail": ["Gmail"],
    "outlook": ["Outlook", "Microsoft Outlook"], "microsoft outlook": ["Outlook", "Microsoft Outlook"],
    "yahoo mail": ["Yahoo Mail"], "icloud mail": None, "aol mail": ["AOL Mail"], "zoho mail": ["Zoho Mail"],
    "apple mail": None, "em client": ["eM Client"], "mailbird": ["Mailbird"], "postbox": ["Postbox"],
    "skype": ["Skype"], "zoom": ["Zoom", "Zoom Workplace"], "google meet": ["Google Meet"],
    "microsoft teams": ["Microsoft Teams"], "cisco webex": ["Webex"], "gotomeeting": ["GoToMeeting"],
    "slack": ["Slack"], "asana": ["Asana"], "trello": None, "basecamp": None,
    "nordvpn": ["NordVPN"], "expressvpn": ["ExpressVPN"], "cyberghost": ["CyberGhost VPN", "CyberGhost"],
    "surfshark": ["Surfshark"], "ipvanish": ["IPVanish"], "hotspot shield": ["Hotspot Shield"],
    "evernote": ["Evernote"], "microsoft onenote": ["Microsoft OneNote", "OneNote"], "google keep": ["Google Keep", "Google Keep - Notes and Lists"],
    "apple notes": None, "simplenote": ["Simplenote"], "notion": ["Notion"],
    "google calendar": ["Google Calendar"], "microsoft outlook calendar": None, "apple calendar": None, "yahoo calendar": None,
    "todoist": ["Todoist"], "microsoft to do": ["Microsoft To Do"], "ticktick": ["TickTick"], "any.do": ["Any.do"],
    "dropbox": ["Dropbox"], "google drive": ["Google Drive"], "google drive & docs": ["Google Drive"],
    "microsoft onedrive": ["OneDrive", "Microsoft OneDrive"], "icloud": ["iCloud"],
    "wetransfer": ["WeTransfer"], "send anywhere": ["Send Anywhere"], "filemail": ["Filemail"], "smash": None,
    "google maps": ["Google Maps"], "apple maps": None, "waze": ["Waze"],
    "microsoft office": ["Microsoft Office", "Microsoft 365", "Microsoft 365 Copilot"],
    "microsoft 365": ["Microsoft Office", "Microsoft 365", "Microsoft 365 Copilot"], "apple iwork": None, "google workspace": None,
    "mint": None, "you need a budget (ynab)": ["YNAB"], "pocketguard": ["PocketGuard"], "quicken": ["Quicken"], "goodbudget": ["Goodbudget"],
    "steam": ["Steam"], "epic games store": ["Epic Games", "Epic Games Launcher", "Epic Games Store"],
    "ubisoft connect": None, "battle.net": None, "plex": ["Plex"], "emby": ["Emby"],
    "windows media player": ["Windows Media Player"], "quicktime": ["QuickTime Player"], "kmplayer": ["KMPlayer"],
    "google photos": ["Google Photos"], "windows photo viewer": None, "apple photos": None, "irfanview": None,
    "apple podcasts": ["Apple Podcasts"], "spotify": None, "google podcasts": None, "pocket casts": ["Pocket Casts"], "overcast": ["Overcast"],
    "utorrent": ["uTorrent", "µTorrent", "uTorrent Classic"], "bittorrent": ["BitTorrent", "BitTorrent Classic"],
    "paint.net": ["Paint.NET", "paint.net"], "corel paintshop pro": ["PaintShop Pro", "Corel PaintShop Pro"], "affinity photo": ["Affinity Photo", "Affinity Photo 2"],
    "final cut pro": ["Final Cut Pro"], "davinci resolve": ["DaVinci Resolve"], "imovie": ["iMovie"], "sony vegas pro": ["VEGAS Pro"],
    "garageband": None, "fl studio": None, "ableton live": None,
    "xsplit": ["XSplit Broadcaster"], "streamlabs obs": ["Streamlabs", "Streamlabs Desktop"], "twitch studio": None, "wirecast": ["Wirecast"],
    "snagit": ["Snagit"], "lightshot": ["Lightshot"], "gyazo": ["Gyazo"],
    "autodesk maya": ["Autodesk Maya", "Maya"], "cinema 4d": ["Cinema 4D"], "3ds max": ["3ds Max", "Autodesk 3ds Max"], "sketchup": ["SketchUp"],
    "axcrypt": ["AxCrypt"], "winrar": None, "lastpass": ["LastPass"], "1password": ["1Password"], "dashlane": ["Dashlane"],
    "nordpass": ["NordPass"], "roboform": ["RoboForm"],
    "google authenticator": ["Google Authenticator"], "authy": ["Authy", "Twilio Authy", "Twilio Authy Authenticator"],
    "microsoft authenticator": ["Microsoft Authenticator"], "lastpass authenticator": ["LastPass Authenticator"], "duo mobile": ["Duo Mobile"],
    "twitter": ["Twitter"], "pocket": ["Pocket"], "youtube": ["YouTube"], "google hangouts": None, "keybase": None,
    "google search": ["Google"], "google news": ["Google News"], "facebook": ["Facebook"], "instagram": ["Instagram"],
    "reddit": ["Reddit"], "minecraft": ["Minecraft"], "endnote": ["EndNote"], "calibre": None,
}


# In one section and not in another: a list of tasks is no chat, and what keeps photos does
# not develop them.
NOT_THERE = {("Team Collaboration", "asana"), ("Photo Management", "adobe lightroom")}

# Recommended for it, and yet it does another job: what develops raw photos does not paint,
# and a call is no meeting with pictures and a shared screen.
NOT_FOR = {
    ("Paint.NET", "RawTherapee"), ("Paint.NET", "darktable"), ("PaintShop Pro", "RawTherapee"),
    ("PaintShop Pro", "darktable"), ("GoToMeeting", "Mumble"),
}

# Who makes each, as stores begin their names: a name by itself can be anybody's (a game
# called Line, a messenger called Messenger).
MAKERS = {
    "1Password": ["AgileBits", "1Password"], "3ds Max": ["Autodesk"], "Adobe Acrobat": ["Adobe"],
    "Adobe After Effects": ["Adobe"], "Adobe Audition": ["Adobe"], "Adobe Illustrator": ["Adobe"],
    "Adobe InDesign": ["Adobe"], "Adobe Lightroom": ["Adobe"], "Adobe Photoshop": ["Adobe"],
    "Adobe Premiere Pro": ["Adobe"], "Affinity Photo": ["Serif", "Canva", "Affinity"], "Any.do": ["Any.do"],
    "AOL Mail": ["AOL", "Yahoo"], "Apple Podcasts": ["Apple"], "Asana": ["Asana"], "Authy": ["Twilio", "Authy"],
    "Autodesk Maya": ["Autodesk"], "AxCrypt": ["AxCrypt"], "Cinema 4D": ["Maxon"], "CyberGhost VPN": ["CyberGhost"],
    "Dashlane": ["Dashlane"], "DaVinci Resolve": ["Blackmagic"], "Discord": ["Discord"], "Dropbox": ["Dropbox"],
    "Duo Mobile": ["Duo Security", "Cisco"], "eM Client": ["eM Client"], "Emby": ["Emby"], "EndNote": ["Clarivate"],
    "Epic Games": ["Epic Games"], "Evernote": ["Evernote", "Bending Spoons"], "ExpressVPN": ["ExpressVPN", "Express VPN"],
    "Facebook": ["Meta", "Facebook"], "Filemail": ["Filemail"], "Final Cut Pro": ["Apple"], "Gmail": ["Google"],
    "Goodbudget": ["Dayspring", "Goodbudget"], "Google": ["Google"], "Google Authenticator": ["Google"],
    "Google Calendar": ["Google"], "Google Chrome": ["Google"], "Google Drive": ["Google"], "Google Keep": ["Google"],
    "Google Maps": ["Google"], "Google Meet": ["Google"], "Google News": ["Google"], "Google Photos": ["Google"],
    "Gyazo": ["Helpfeel", "Nota", "Gyazo"], "Hotspot Shield": ["Aura", "Pango", "AnchorFree", "Hotspot Shield"],
    "iCloud": ["Apple"], "iMovie": ["Apple"], "IPVanish": ["IPVanish", "Mudhook"], "KMPlayer": ["Pandora", "PandoraTV", "KMP"],
    "LastPass": ["LastPass", "LogMeIn"], "LastPass Authenticator": ["LastPass", "LogMeIn"], "Lightshot": ["Skillbrains"],
    "LINE": ["LINE Corporation", "LINE (LY", "LY Corporation"], "Mailbird": ["Mailbird"],
    "Messenger": ["Meta", "Facebook"], "Microsoft Authenticator": ["Microsoft"], "Microsoft Edge": ["Microsoft"],
    "Microsoft Office": ["Microsoft"], "Microsoft OneNote": ["Microsoft"], "Microsoft Teams": ["Microsoft"],
    "Microsoft To Do": ["Microsoft"], "Minecraft": ["Mojang", "Microsoft"], "NordPass": ["NordPass", "Nord Security"],
    "NordVPN": ["Nord Security", "NordVPN", "Tefincom"], "Notion": ["Notion Labs", "Notion"], "OneDrive": ["Microsoft"],
    "Opera": ["Opera"], "Outlook": ["Microsoft"], "Overcast": ["Overcast", "Marco Arment"], "Paint.NET": ["dotPDN"],
    "PaintShop Pro": ["Corel", "Alludo"], "Plex": ["Plex"], "Pocket": ["Mozilla", "Read It Later"],
    "Pocket Casts": ["Automattic", "Pocket Casts", "Podcast Media", "Shifty Jelly"], "PocketGuard": ["PocketGuard"],
    "Postbox": ["Postbox"], "Quicken": ["Quicken"], "QuickTime Player": ["Apple"], "Reddit": ["reddit"],
    "RoboForm": ["Siber"], "Safari": ["Apple"], "Send Anywhere": ["Estmob", "Rakuten Symphony"],
    "Simplenote": ["Automattic", "Simplenote"], "SketchUp": ["Trimble", "SketchUp"], "Skype": ["Skype", "Microsoft"],
    "Slack": ["Slack"], "Snagit": ["TechSmith"], "Snapchat": ["Snap Inc", "Snap, Inc", "Snapchat"], "Steam": ["Valve"],
    "Streamlabs": ["Streamlabs", "Logitech", "General Workings"], "Surfshark": ["Surfshark"], "Telegram": ["Telegram"],
    "TickTick": ["TickTick", "Appest"], "Todoist": ["Doist"], "Twitter": ["Twitter", "X Corp"],
    "VEGAS Pro": ["MAGIX", "VEGAS", "Boris"], "Viber": ["Viber", "Rakuten Viber"], "Waze": ["Waze"], "Webex": ["Cisco", "Webex"],
    "WeChat": ["WeChat", "Tencent"], "WeTransfer": ["WeTransfer"], "WhatsApp": ["WhatsApp", "Meta"],
    "Windows Media Player": ["Microsoft"], "Wirecast": ["Telestream"], "XSplit Broadcaster": ["SplitmediaLabs", "XSplit"],
    "Yahoo Mail": ["Yahoo"], "YNAB": ["YNAB", "You Need A Budget"], "YouTube": ["Google", "YouTube"],
    "Zoho Mail": ["Zoho"], "Zoom": ["Zoom"],
}


def small(name):
    return re.sub(r"[^a-z0-9+µ]", "", name.lower())


def front(path):
    with open(path, encoding="utf-8") as f:
        return yaml.safe_load(f.read().split("---")[1])


def switching(folder):
    """{what is left: (page, [apps to go to])}, in the order the site has them."""
    def pages(kind):
        root = os.path.join(folder, "content", kind)
        for slug in sorted(os.listdir(root)):
            for name in ("_index.en.md", "index.en.md"):
                path = os.path.join(root, slug, name)
                if os.path.exists(path):
                    yield slug, front(path)

    apps = dict(pages("use"))
    found = {}
    for slug, page in pages("replaces"):
        first = [a for a in page.get("order") or [] if a in apps]
        rest = [a for a, said in apps.items() if slug in (said.get("replaces") or []) and a not in first]
        found[page["title"]] = (slug, [apps[a]["title"] for a in first + rest])
    return found


def privacy(path):
    with open(path, encoding="utf-8") as f:
        whole = yaml.safe_load(f)
    for category in whole["categories"]:
        for section in category["sections"]:
            if section["name"] in SECTIONS:
                for left in section.get("alternativeTo") or []:
                    if (section["name"], left) in NOT_THERE:
                        continue
                    yield left, [service["name"] for service in section.get("services") or []]


def main():
    known = {}
    for file, inside in (("essentials.json", "apps"), ("alike.json", "groups")):
        with open(os.path.join(DATA, file), encoding="utf-8") as f:
            rows = json.load(f)[inside]
        for app in [m for g in rows for m in g["members"]] if inside == "groups" else rows:
            if app.get("ids"):
                known.setdefault(app["name"], app["ids"])
    kept, left = {}, {}

    def add(name, others, source, page):
        names = LEFT.get(name.lower(), [name])
        if not names:
            return
        ids = next((known[title] for title in names if title in known), [])
        entry = left.setdefault(names[0], {"names": names, "makers": MAKERS.get(names[0], []), "ids": ids, "from": {}, "apps": []})
        for other in others:
            if other not in APPS:
                continue
            title, ids = APPS[other]
            title = title or other
            if small(title) in map(small, names) or (names[0], title) in NOT_FOR:
                continue
            if not ids:
                ids = known[title]
            kept[title] = {"name": title, "ids": ids}
            entry["from"].setdefault(source, page)
            if title not in entry["apps"]:
                entry["apps"].append(title)

    for name, (slug, others) in switching(sys.argv[1]).items():
        add(name, others, "switching.software", f"https://switching.software/replaces/{slug}/")
    for name, others in privacy(sys.argv[2]):
        add(name, others, "Awesome Privacy", "https://github.com/Lissy93/awesome-privacy")
    out = {
        "about": "Apps that can stand in for a well-known one, as switching.software (https://switching.software, "
        "by its contributors, CC BY-SA 4.0) and Awesome Privacy (https://github.com/Lissy93/awesome-privacy, CC0 1.0) "
        "recommend them, cut down to apps Crumpet Fetch has ids for. This file is under CC BY-SA 4.0 "
        "(https://creativecommons.org/licenses/by-sa/4.0/). Made by scripts/alternatives.py.",
        "made": datetime.date.today().isoformat(),
        "apps": [kept[name] for name in sorted(kept, key=str.lower)],
        "instead": [left[name] for name in sorted(left, key=str.lower) if left[name]["apps"]],
    }
    nobody = [entry["names"][0] for entry in out["instead"] if not entry["makers"]]
    if nobody:
        sys.exit(f"Whose are these? Say so in MAKERS: {nobody}")
    lines = json.dumps(out, ensure_ascii=False, separators=(",", ":"))
    lines = lines.replace('},{"name', '},\n{"name').replace('"apps":[{', '"apps":[\n{').replace('"instead":[{', '"instead":[\n{')
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(lines + "\n")
    print(f"{len(out['apps'])} apps to go to, for {len(out['instead'])} written to {os.path.normpath(OUT)}")
    unused = sorted(set(APPS) - {n for n in APPS if (APPS[n][0] or n) in kept})
    print("never used:", unused)


if __name__ == "__main__":
    main()
