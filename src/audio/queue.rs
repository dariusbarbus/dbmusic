use std::time::{SystemTime, UNIX_EPOCH};

use crate::library::TrackId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    Track,
    Queue,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Queue {
    items: Vec<TrackId>,
    order: Vec<usize>,
    cursor: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
}

impl Queue {
    pub fn set_tracks(&mut self, tracks: Vec<TrackId>) {
        self.items = tracks;
        self.order = (0..self.items.len()).collect();
        self.cursor = (!self.items.is_empty()).then_some(0);

        if self.shuffle {
            self.shuffle_order(None);
        }
    }

    pub fn add(&mut self, track: TrackId) {
        self.items.push(track);
        self.rebuild_order(self.current());

        if self.cursor.is_none() {
            self.cursor = Some(0);
        }
    }

    pub fn play_now(&mut self, track: TrackId) -> TrackId {
        let item_index = self.find_or_push(track);
        self.rebuild_order(Some(track));
        self.cursor = self.order.iter().position(|&index| index == item_index);
        track
    }

    pub fn play_next(&mut self, track: TrackId) {
        let item_index = self.find_or_push(track);

        if self.order.contains(&item_index) {
            self.order.retain(|&index| index != item_index);
        }

        match self.cursor {
            Some(cursor) => self
                .order
                .insert((cursor + 1).min(self.order.len()), item_index),
            None => {
                self.order.insert(0, item_index);
                self.cursor = Some(0);
            }
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }

        let current = self.current();
        self.items.remove(index);
        self.rebuild_order(current);
    }

    pub fn reorder(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return;
        }

        let current = self.current();
        let item = self.items.remove(from);
        self.items.insert(to, item);
        self.rebuild_order(current);
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.cursor = None;
    }

    pub fn current(&self) -> Option<TrackId> {
        self.cursor
            .and_then(|cursor| self.order.get(cursor))
            .and_then(|&item_index| self.items.get(item_index))
            .copied()
    }

    pub fn advance(&mut self) -> Option<TrackId> {
        match (self.cursor, self.repeat) {
            (None, _) => None,
            (Some(_), RepeatMode::Track) => self.current(),
            (Some(cursor), RepeatMode::Off) if cursor + 1 >= self.order.len() => {
                self.cursor = None;
                None
            }
            (Some(cursor), RepeatMode::Queue) if cursor + 1 >= self.order.len() => {
                self.cursor = Some(0);
                self.current()
            }
            (Some(cursor), _) => {
                self.cursor = Some(cursor + 1);
                self.current()
            }
        }
    }

    pub fn previous(&mut self) -> Option<TrackId> {
        match (self.cursor, self.repeat) {
            (None, _) => None,
            (Some(_), RepeatMode::Track) => self.current(),
            (Some(0), RepeatMode::Queue) if !self.order.is_empty() => {
                self.cursor = Some(self.order.len() - 1);
                self.current()
            }
            (Some(0), _) => self.current(),
            (Some(cursor), _) => {
                self.cursor = Some(cursor - 1);
                self.current()
            }
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }

        let current = self.current();
        self.shuffle = on;
        self.rebuild_order(current);
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn is_shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    fn find_or_push(&mut self, track: TrackId) -> usize {
        if let Some(index) = self.items.iter().position(|&candidate| candidate == track) {
            index
        } else {
            self.items.push(track);
            self.items.len() - 1
        }
    }

    fn rebuild_order(&mut self, current: Option<TrackId>) {
        self.order = (0..self.items.len()).collect();

        if self.shuffle {
            self.shuffle_order(current);
        }

        self.cursor = current
            .and_then(|track| {
                self.order
                    .iter()
                    .position(|&item_index| self.items.get(item_index).copied() == Some(track))
            })
            .or_else(|| (!self.items.is_empty()).then_some(0));
    }

    fn shuffle_order(&mut self, current: Option<TrackId>) {
        let mut rng = TinyRng::new();

        for i in (1..self.order.len()).rev() {
            let j = rng.next_usize(i + 1);
            self.order.swap(i, j);
        }

        if let Some(current) = current {
            if let Some(cursor) = self.cursor {
                if let Some(current_position) = self
                    .order
                    .iter()
                    .position(|&item_index| self.items.get(item_index).copied() == Some(current))
                {
                    let target = cursor.min(self.order.len().saturating_sub(1));
                    self.order.swap(target, current_position);
                    self.cursor = Some(target);
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
struct TinyRng {
    state: u64,
}

impl TinyRng {
    fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0xA5A5_5A5A_D3D3_C3C3);

        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_usize(&mut self, upper_bound: usize) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state as usize) % upper_bound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[i64]) -> Vec<TrackId> {
        values.iter().copied().map(TrackId).collect()
    }

    #[test]
    fn empty_queue_has_no_current_or_navigation() {
        let mut queue = Queue::default();

        assert_eq!(queue.current(), None);
        assert_eq!(queue.advance(), None);
        assert_eq!(queue.previous(), None);
    }

    #[test]
    fn single_item_queue_stops_after_advance_without_repeat() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1]));

        assert_eq!(queue.current(), Some(TrackId(1)));
        assert_eq!(queue.advance(), None);
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn queue_repeat_wraps_at_end() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1, 2]));
        queue.set_repeat(RepeatMode::Queue);

        assert_eq!(queue.advance(), Some(TrackId(2)));
        assert_eq!(queue.advance(), Some(TrackId(1)));
    }

    #[test]
    fn track_repeat_replays_same_item() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1, 2, 3]));
        queue.set_repeat(RepeatMode::Track);

        assert_eq!(queue.current(), Some(TrackId(1)));
        assert_eq!(queue.advance(), Some(TrackId(1)));
        assert_eq!(queue.previous(), Some(TrackId(1)));
    }

    #[test]
    fn shuffle_preserves_current_item_position_when_enabled() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1, 2, 3, 4, 5]));
        queue.advance();
        let cursor_before = queue.cursor;
        let current_before = queue.current();

        queue.set_shuffle(true);

        assert_eq!(queue.cursor, cursor_before);
        assert_eq!(queue.current(), current_before);
        assert_eq!(queue.len(), 5);
    }

    #[test]
    fn play_next_places_track_after_current() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1, 2, 3]));

        queue.play_next(TrackId(4));

        assert_eq!(queue.advance(), Some(TrackId(4)));
        assert_eq!(queue.advance(), Some(TrackId(2)));
    }

    #[test]
    fn remove_and_reorder_keep_current_track_when_possible() {
        let mut queue = Queue::default();
        queue.set_tracks(ids(&[1, 2, 3]));
        queue.advance();

        queue.reorder(1, 2);
        assert_eq!(queue.current(), Some(TrackId(2)));

        queue.remove(0);
        assert_eq!(queue.current(), Some(TrackId(2)));
    }
}
