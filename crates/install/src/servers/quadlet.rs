//! The files that tell systemd how to run an app's containers (Podman calls them Quadlet).
//!
//! Everything an app is and is not allowed is written here, and nowhere else: an entry of
//! the list cannot ask for more (see `crumpet_fetch::servers`).

use super::Installed;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::servers::Part;

/// Whether what is written into these files unquoted means itself there: systemd and
/// Podman read spaces, quotes, `%`, `$`, `\` and `:` as something else.
fn plain(path: &str) -> bool {
    path.starts_with('/') && !path.contains(|c: char| c.is_whitespace() || c.is_control() || "%$\\:\"',;#".contains(c))
}

/// What one part of an app is called, by Podman and (with `.service`) by systemd.
pub fn called(id: &str, part: usize, name: &str) -> String {
    match part {
        0 => format!("crumpet-{id}"),         // (not shown)
        _ => format!("crumpet-{id}--{name}"), // (not shown)
    }
}

/// The names of an app's parts, the one that is opened first.
pub fn names(installed: &Installed) -> Vec<String> {
    let parts = installed.app.parts.iter().enumerate();
    parts.map(|(at, part)| called(&installed.app.id, at, &part.name)).collect()
}

/// The files for an app whose own folder is `home`: each one's name, and what is in it.
pub fn files(installed: &Installed, home: &str) -> Result<Vec<(String, String)>> {
    if !plain(home) {
        return Err(Error::Unsupported(format!(
            "Apps for a home server can't be kept in {home}: its name has a character in it that can't be used here."
        )));
    }
    let app = &installed.app;
    let network = format!("crumpet-{}.network", app.id); // (not shown)
    let mut files = Vec::new();
    if app.parts.len() > 1 {
        let text = "# Written by Crumpet Market.\n[Network]\nLabel=org.crumpet.server\n";
        files.push((network.clone(), text.to_string()));
    }
    for (at, part) in app.parts.iter().enumerate() {
        let text = container(installed, home, at, part, (app.parts.len() > 1).then_some(network.as_str()));
        files.push((format!("{}.container", called(&app.id, at, &part.name)), text));
        // (not shown)
    }
    Ok(files)
}

fn container(installed: &Installed, home: &str, at: usize, part: &Part, network: Option<&str>) -> String {
    let app = &installed.app;
    let names = names(installed);
    let mut lines: Vec<String> = Vec::new();
    let mut say = |line: String| lines.push(line);
    say("# Written by Crumpet Market, and written again whenever it changes the app.".into()); // (not shown)
    say("[Unit]".into());
    say(format!("Description={} ({})", app.name, part.name));
    if at == 0 {
        for other in &names[1..] {
            say(format!("Requires={other}.service"));
            say(format!("After={other}.service"));
        }
    } else {
        say(format!("PartOf={}.service", names[0]));
    }
    say("\n[Container]".into());
    say(format!("ContainerName={}", names[at]));
    say(format!("Image={}", part.pinned()));
    // Nothing of an administrator's, not even inside its own container, and no way to get
    // any later.
    say("DropCapability=all".into());
    for right in &part.rights {
        say(format!("AddCapability=CAP_{right}"));
    }
    say("NoNewPrivileges=true".into());
    if let Some(network) = network {
        // (Reached by the other parts under its plain name.)
        say(format!("Network={network}:alias={}", part.name));
    }
    if at == 0 {
        // Only this computer, until the person shares it.
        let who = if installed.shared { "" } else { "127.0.0.1:" };
        say(format!("PublishPort={who}{}:{}", installed.port, app.listens()));
    }
    for (name, word) in &part.says {
        say(format!("Environment={name}={word}"));
    }
    if !part.secrets.is_empty() {
        say(format!("EnvironmentFile={home}/secrets/{}.env", part.name));
    }
    for keeps in &part.keeps {
        let under = if keeps.again { "again" } else { "data" };
        say(format!("Volume={home}/{under}/{}/{}:{}:Z", part.name, keeps.name, keeps.at));
    }
    if at == 0 {
        let given: Vec<_> = app.folders.iter().filter(|one| installed.folders.contains_key(&one.key)).collect();
        for folder in &given {
            // By way of a link of our own, so that nothing in the folder's real name can
            // mean anything here.
            let may = if folder.writes { "" } else { ":ro" };
            say(format!("Volume={home}/folders/{}:{}{may}", folder.key, folder.at));
        }
        if !given.is_empty() {
            // Where SELinux is on, a container cannot read a person's own files. The other
            // way is to mark all of them for containers, which would change every file the
            // person has there; the rest of what keeps the app apart stays as it is.
            say("SecurityLabelDisable=true".into());
        }
    }
    say("\n[Service]".into());
    say("Restart=always".into());
    say("RestartSec=5".into());
    say("TimeoutStartSec=300".into());
    if at == 0 && !installed.off {
        say("\n[Install]\nWantedBy=default.target".into());
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crumpet_fetch::servers::bundled;

    fn jellyfin() -> Installed {
        let mut installed = Installed::of(bundled().remove(0), 8096);
        installed.folders.insert("video".into(), "/mnt/My Films: 50% \"new\"".into());
        installed
    }

    #[test]
    fn an_app_gets_what_it_needs_and_nothing_else() {
        let files = files(&jellyfin(), "/home/a/.local/share/crumpet/servers/jellyfin").unwrap();
        assert_eq!(files.len(), 1);
        let (name, text) = &files[0];
        assert_eq!(name, "crumpet-jellyfin.container");
        let has = |line: &str| text.lines().any(|one| one == line);
        assert!(has("DropCapability=all") && has("NoNewPrivileges=true"), "{text}");
        assert!(has("PublishPort=127.0.0.1:8096:8096"), "only this computer: {text}");
        assert!(has("Volume=/home/a/.local/share/crumpet/servers/jellyfin/folders/video:/media/video:ro"), "{text}");
        assert!(!text.contains("My Films") && !text.contains("/media/music"), "{text}");
        assert!(text.contains("@sha256:") && !text.contains(":latest"), "{text}");
        for never in ["Privileged", "PodmanArgs", "Network=host", "AddDevice", "podman.sock", "docker.sock"] {
            assert!(!text.contains(never), "{never}: {text}");
        }
    }

    #[test]
    fn it_is_shared_and_kept_off_only_when_asked() {
        let mut one = jellyfin();
        one.shared = true;
        one.off = true;
        let text = files(&one, "/home/a/x").unwrap().remove(0).1;
        assert!(text.contains("PublishPort=8096:8096\n") && !text.contains("WantedBy"), "{text}");
    }

    #[test]
    fn a_folder_whose_name_would_mean_something_else_is_turned_down() {
        for home in ["/home/a b/x", "/home/%h", "relative", "/home/a:b", "/home/a\nExecStart=x"] {
            assert!(files(&jellyfin(), home).is_err(), "{home}");
        }
    }

    #[test]
    fn an_app_of_several_parts_has_a_network_of_its_own_and_opens_one_port() {
        let mut one = jellyfin();
        let mut base = one.app.parts[0].clone();
        base.name = "database".into();
        base.rights = vec!["CHOWN".into()];
        base.secrets.insert("PASSWORD".into(), "database".into());
        one.app.parts.push(base);
        let files = files(&one, "/home/a/x").unwrap();
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["crumpet-jellyfin.network", "crumpet-jellyfin.container", "crumpet-jellyfin--database.container"]
        );
        assert!(files[1].1.contains("Requires=crumpet-jellyfin--database.service"));
        assert!(!files[2].1.contains("PublishPort") && files[2].1.contains("AddCapability=CAP_CHOWN"));
        assert!(files[2].1.contains("EnvironmentFile=/home/a/x/secrets/database.env"));
    }
}
