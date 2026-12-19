//! NTS Radio as a built-in addon: live channels, Infinite Mixtapes, every
//! show and its archive, and search.

use anyhow::Result;

use super::{Item, Manifest, Page, Play, Section};
use crate::nts::{Client, Episode, Show};

pub fn manifest() -> Manifest {
    Manifest {
        id: "nts".into(),
        name: "NTS".into(),
        description: "NTS Radio: two live channels, Infinite Mixtapes and the full show archive.".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        icon: "lucide:radio-tower".into(),
        search_hint: "Search NTS shows and episodes".into(),
        capabilities: vec!["home".into(), "search".into()],
        protocol: super::PROTOCOL,
        endpoint: String::new(),
        builtin: true,
        ..Default::default()
    }
}

fn show_item(s: &Show) -> Item {
    Item {
        id: format!("show:{}", s.alias),
        title: s.name.clone(),
        subtitle: [s.location.as_str(), &s.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", ")]
            .iter()
            .filter(|x| !x.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · "),
        description: s.description.clone(),
        image: s.image.clone(),
        tags: s.genres.clone(),
        browse: Some(format!("show:{}", s.alias)),
        ..Default::default()
    }
}

fn episode_item(e: &Episode, show_name: Option<&str>) -> Item {
    Item {
        id: format!("ep:{}:{}", e.show_alias, e.alias),
        title: e.name.clone(),
        subtitle: show_name.map(str::to_string).unwrap_or_default(),
        description: e.description.clone(),
        image: e.image.clone(),
        date: e.broadcast.clone(),
        tags: e.genres.clone(),
        play: e.audio_url.clone().map(|url| Play { url, via: "ytdlp".into() }),
        browse: Some(format!("show:{}", e.show_alias)),
        ..Default::default()
    }
}

pub async fn home(nts: &Client) -> Result<Page> {
    let (live, mixtapes, shows) = futures::join!(nts.live(), nts.mixtapes(), nts.all_shows(false));
    let mut sections = vec![];
    if let Ok(live) = live {
        sections.push(Section {
            title: "Live now".into(),
            layout: "live".into(),
            items: live
                .iter()
                .map(|c| Item {
                    id: format!("live:{}", c.channel),
                    title: format!("NTS {}", c.channel),
                    subtitle: c.now.title.clone(),
                    description: c.next.first().map(|n| format!("Next: {}", n.title)).unwrap_or_default(),
                    image: c.now.image.clone(),
                    tags: c.now.genres.clone(),
                    live: true,
                    play: Some(Play { url: c.stream_url.clone(), via: "direct".into() }),
                    browse: (!c.now.show_alias.is_empty()).then(|| format!("show:{}", c.now.show_alias)),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    if let Ok(m) = mixtapes {
        sections.push(Section {
            title: "Infinite Mixtapes".into(),
            layout: "cards".into(),
            items: m
                .iter()
                .map(|m| Item {
                    id: format!("mixtape:{}", m.alias),
                    title: m.title.clone(),
                    subtitle: m.subtitle.clone(),
                    description: m.description.clone(),
                    image: m.image.clone(),
                    live: true,
                    play: Some(Play { url: m.stream_url.clone(), via: "direct".into() }),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }
    let shows = shows?;
    sections.push(Section {
        title: "Shows".into(),
        layout: "cards".into(),
        items: shows.iter().take(24).map(show_item).collect(),
        more: Some("shows".into()),
        more_label: Some(format!("All {} shows", shows.len())),
    });
    Ok(Page { title: "NTS".into(), subtitle: "Don't Assume".into(), sections, ..Default::default() })
}

pub async fn browse(nts: &Client, id: &str) -> Result<Page> {
    if id == "shows" {
        let mut shows = nts.all_shows(false).await?;
        shows.sort_by_key(|s| s.name.to_lowercase());
        return Ok(Page {
            title: "All shows".into(),
            subtitle: format!("{} shows, A to Z", shows.len()),
            sections: vec![Section { title: String::new(), layout: "cards".into(), items: shows.iter().map(show_item).collect(), ..Default::default() }],
            ..Default::default()
        });
    }
    // show:<alias> or show:<alias>@<offset>
    let rest = id.strip_prefix("show:").ok_or_else(|| anyhow::anyhow!("Unknown NTS page {id}"))?;
    let (alias, offset) = rest.split_once('@').map(|(a, o)| (a, o.parse().unwrap_or(0))).unwrap_or((rest, 0));
    let (show, eps) = futures::join!(nts.show(alias), nts.episodes(alias, offset));
    let show = show?;
    let eps = eps?;
    let next = eps.offset + eps.episodes.len() as u64;
    let section = Section {
        title: if offset == 0 { "Episodes".into() } else { String::new() },
        layout: "rows".into(),
        items: eps.episodes.iter().map(|e| Item { browse: None, ..episode_item(e, None) }).collect(),
        more: (next < eps.total).then(|| format!("show:{alias}@{next}")),
        more_label: Some("Load more".into()),
    };
    Ok(Page {
        title: show.name.clone(),
        subtitle: [show.location.as_str(), show.frequency.as_str(), &format!("{} episodes", eps.total)]
            .iter()
            .filter(|x| !x.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · "),
        description: show.description.clone(),
        image: show.image.clone(),
        sections: vec![section],
        ..Default::default()
    })
}

pub async fn search(nts: &Client, q: &str) -> Result<Page> {
    let r = nts.search(q).await?;
    let mut sections = vec![];
    if !r.shows.is_empty() {
        sections.push(Section { title: "Shows".into(), layout: "cards".into(), items: r.shows.iter().map(show_item).collect(), ..Default::default() });
    }
    if !r.episodes.is_empty() {
        sections.push(Section { title: "Episodes".into(), layout: "rows".into(), items: r.episodes.iter().map(|e| episode_item(e, None)).collect(), ..Default::default() });
    }
    Ok(Page { title: format!("“{}” on NTS", q.trim()), sections, ..Default::default() })
}
