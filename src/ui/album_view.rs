use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{self as gtk, Orientation};

use crate::app::state::SharedAppState;
use crate::library::TrackId;
use crate::ui::library_view::{placeholder_box, AlbumGroup, LibraryModels};

const FIELD_SEPARATOR: char = '\t';

pub fn build_albums_view(state: SharedAppState, models: &LibraryModels) -> gtk::Widget {
    let selected_album_tracks = Rc::new(RefCell::new(Vec::<TrackId>::new()));
    let album_track_store = gio::ListStore::new::<gtk::StringObject>();

    let album_selection = gtk::SingleSelection::new(Some(models.albums.clone()));
    let album_grid = gtk::GridView::new(Some(album_selection), Some(album_tile_factory()));
    album_grid.set_vexpand(true);
    album_grid.set_hexpand(true);
    album_grid.set_single_click_activate(true);

    let track_selection = gtk::SingleSelection::new(Some(album_track_store.clone()));
    let track_list = gtk::ListView::new(Some(track_selection), Some(album_track_factory()));
    track_list.set_vexpand(true);
    track_list.set_hexpand(true);
    track_list.set_single_click_activate(false);

    {
        let groups = models.album_groups.clone();
        let selected_album_tracks = selected_album_tracks.clone();
        let album_track_store = album_track_store.clone();
        let state = state.clone();
        album_grid.connect_activate(move |_, position| {
            album_track_store.remove_all();
            selected_album_tracks.borrow_mut().clear();

            let Some(group) = groups.borrow().get(position as usize).cloned() else {
                return;
            };
            selected_album_tracks
                .borrow_mut()
                .extend(group.track_ids.iter().copied());

            let tracks = state.borrow().tracks_snapshot();
            for track_id in &group.track_ids {
                if let Some(item) = tracks.iter().find(|item| item.track.id == *track_id) {
                    album_track_store.append(&gtk::StringObject::new(&track_row(
                        &item.track.title,
                        item.track.track_number,
                    )));
                }
            }

            println!("Album selected: {} - {}", group.artist, group.title);
        });
    }

    {
        let state = state.clone();
        let selected_album_tracks = selected_album_tracks.clone();
        track_list.connect_activate(move |_, position| {
            let track_ids = selected_album_tracks.borrow().clone();
            let Some(track_id) = track_ids.get(position as usize).copied() else {
                return;
            };
            state.borrow_mut().play_track_ids_from(track_ids, track_id);
        });
    }

    let split = gtk::Paned::builder()
        .orientation(Orientation::Horizontal)
        .wide_handle(true)
        .start_child(&scrolled(album_grid))
        .end_child(&scrolled(track_list))
        .resize_start_child(true)
        .resize_end_child(true)
        .build();
    split.set_position(520);

    let wrapper = placeholder_box("Albums");
    wrapper.append(&split);
    wrapper.upcast()
}

fn album_tile_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("factory setup object should be a ListItem");
        let tile = gtk::Box::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        tile.append(
            &gtk::Image::builder()
                .icon_name("audio-x-generic-symbolic")
                .pixel_size(72)
                .build(),
        );
        tile.append(
            &gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build(),
        );
        tile.append(
            &gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["dim-label"])
                .build(),
        );
        list_item.set_child(Some(&tile));
    });
    factory.connect_bind(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("factory bind object should be a ListItem");
        let Some(tile) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::Box>().ok())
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
        let mut fields = row.split(FIELD_SEPARATOR);
        set_label(&tile, 1, fields.next().unwrap_or_default());
        set_label(&tile, 2, fields.next().unwrap_or_default());
    });
    factory
}

fn album_track_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("factory setup object should be a ListItem");
        let label = gtk::Label::builder()
            .xalign(0.0)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        list_item.set_child(Some(&label));
    });
    factory.connect_bind(|_, object| {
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
        label.set_text(&item.string());
    });
    factory
}

fn set_label(container: &gtk::Box, index: u32, text: &str) {
    let Some(widget) = container.observe_children().item(index) else {
        return;
    };
    if let Ok(label) = widget.downcast::<gtk::Label>() {
        label.set_text(text);
    }
}

fn scrolled(child: impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&child)
        .build()
}

fn track_row(title: &str, track_number: Option<i32>) -> String {
    match track_number {
        Some(number) => format!("{number:02}. {title}"),
        None => title.to_string(),
    }
}

#[allow(dead_code)]
fn _keep_album_group_public(_: AlbumGroup) {}
