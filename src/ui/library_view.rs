use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{self as gtk, Orientation};

use crate::app::state::SharedAppState;
use crate::library::{TrackId, TrackListItem};

const FIELD_SEPARATOR: char = '\t';

#[derive(Debug, Clone)]
pub struct AlbumGroup {
    pub title: String,
    pub artist: String,
    pub track_ids: Vec<TrackId>,
}

#[derive(Clone)]
pub struct LibraryModels {
    pub songs: gio::ListStore,
    pub artists: gio::ListStore,
    pub folders: gio::ListStore,
    pub albums: gio::ListStore,
    pub song_track_ids: Rc<RefCell<Vec<TrackId>>>,
    pub album_groups: Rc<RefCell<Vec<AlbumGroup>>>,
}

impl LibraryModels {
    pub fn new() -> Self {
        Self {
            songs: gio::ListStore::new::<gtk::StringObject>(),
            artists: gio::ListStore::new::<gtk::StringObject>(),
            folders: gio::ListStore::new::<gtk::StringObject>(),
            albums: gio::ListStore::new::<gtk::StringObject>(),
            song_track_ids: Rc::new(RefCell::new(Vec::new())),
            album_groups: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn refresh(&self, tracks: &[TrackListItem]) {
        self.songs.remove_all();
        self.artists.remove_all();
        self.folders.remove_all();
        self.albums.remove_all();
        self.song_track_ids.borrow_mut().clear();
        self.album_groups.borrow_mut().clear();

        let mut artists = BTreeSet::new();
        let mut folders = BTreeSet::new();
        let mut albums: BTreeMap<(String, String), Vec<TrackId>> = BTreeMap::new();

        for item in tracks {
            let artist = item
                .artist_name
                .clone()
                .unwrap_or_else(|| format!("Artist #{}", item.track.artist_id.unwrap_or_default()));
            let album = item
                .album_title
                .clone()
                .unwrap_or_else(|| format!("Album #{}", item.track.album_id.unwrap_or_default()));
            let folder = item.folder_path.to_string_lossy().into_owned();

            self.songs.append(&gtk::StringObject::new(&song_row(
                &item.track.title,
                &artist,
                &album,
                &item.track.format,
            )));
            self.song_track_ids.borrow_mut().push(item.track.id);
            artists.insert(artist.clone());
            folders.insert(folder);
            albums
                .entry((album, artist))
                .or_default()
                .push(item.track.id);
        }

        for artist in artists {
            self.artists.append(&gtk::StringObject::new(&artist));
        }

        for folder in folders {
            self.folders.append(&gtk::StringObject::new(&folder));
        }

        let mut album_groups = self.album_groups.borrow_mut();
        for ((title, artist), track_ids) in albums {
            self.albums
                .append(&gtk::StringObject::new(&album_row(&title, &artist)));
            album_groups.push(AlbumGroup {
                title,
                artist,
                track_ids,
            });
        }
    }
}

pub fn build_songs_view(state: SharedAppState, models: &LibraryModels) -> gtk::Widget {
    let selection = gtk::SingleSelection::new(Some(models.songs.clone()));
    let view = gtk::ColumnView::new(Some(selection));
    view.set_vexpand(true);
    view.set_hexpand(true);
    view.set_single_click_activate(false);

    view.append_column(&gtk::ColumnViewColumn::new(
        Some("Title"),
        Some(text_factory(0)),
    ));
    view.append_column(&gtk::ColumnViewColumn::new(
        Some("Artist"),
        Some(text_factory(1)),
    ));
    view.append_column(&gtk::ColumnViewColumn::new(
        Some("Album"),
        Some(text_factory(2)),
    ));
    view.append_column(&gtk::ColumnViewColumn::new(
        Some("Format"),
        Some(text_factory(3)),
    ));

    view.connect_activate(move |_, position| {
        state.borrow_mut().play_track_at(position as usize);
    });

    scrolled(view).upcast()
}

pub fn build_artists_view(models: &LibraryModels) -> gtk::Widget {
    let selection = gtk::SingleSelection::new(Some(models.artists.clone()));
    let view = gtk::ListView::new(Some(selection), Some(simple_factory()));
    view.set_vexpand(true);
    view.set_hexpand(true);
    scrolled(view).upcast()
}

pub fn build_folders_view(models: &LibraryModels) -> gtk::Widget {
    let selection = gtk::SingleSelection::new(Some(models.folders.clone()));
    let view = gtk::ListView::new(Some(selection), Some(simple_factory()));
    view.set_vexpand(true);
    view.set_hexpand(true);
    scrolled(view).upcast()
}

fn text_factory(field: usize) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("factory setup object should be a ListItem");
        let label = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        list_item.set_child(Some(&label));
    });
    factory.connect_bind(move |_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("factory bind object should be a ListItem");
        let Some(label) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::Label>().ok())
        else {
            return;
        };
        let Some(item) = list_item
            .item()
            .and_then(|item| item.downcast::<gtk::StringObject>().ok())
        else {
            return;
        };

        let row = item.string();
        let value = row.split(FIELD_SEPARATOR).nth(field).unwrap_or_default();
        label.set_text(value);
    });
    factory
}

fn simple_factory() -> gtk::SignalListItemFactory {
    text_factory(0)
}

fn scrolled(child: impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&child)
        .build()
}

fn song_row(title: &str, artist: &str, album: &str, format: &str) -> String {
    [title, artist, album, format].join(&FIELD_SEPARATOR.to_string())
}

fn album_row(title: &str, artist: &str) -> String {
    [title, artist].join(&FIELD_SEPARATOR.to_string())
}

pub fn placeholder_box(title: &str) -> gtk::Box {
    let box_ = gtk::Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    box_.append(&gtk::Label::builder().label(title).xalign(0.0).build());
    box_
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_rows_split_into_expected_fields() {
        let row = song_row("Title", "Artist", "Album", "mp3");
        let fields = row.split(FIELD_SEPARATOR).collect::<Vec<_>>();
        assert_eq!(fields, vec!["Title", "Artist", "Album", "mp3"]);
    }

    #[test]
    fn album_rows_split_into_expected_fields() {
        let row = album_row("Album", "Artist");
        let fields = row.split(FIELD_SEPARATOR).collect::<Vec<_>>();
        assert_eq!(fields, vec!["Album", "Artist"]);
    }
}
