//! Stable indices into a fixed-size world. Readers retain a page directory.
//! The first write to a shared page copies just that page and, if still
//! shared, the directory of page references.
use crate::Item;
use std::ops::{Index, IndexMut};
use std::sync::Arc;

// Items are large and often change in small groups (characters, physics).
const PAGE: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemStore {
    pages: Arc<[Arc<[Item]>]>,
    len: usize,
}

impl From<Vec<Item>> for ItemStore {
    fn from(items: Vec<Item>) -> Self {
        let len = items.len();
        let mut source = items.into_iter();
        let pages = (0..len.div_ceil(PAGE))
            .map(|_| source.by_ref().take(PAGE).collect::<Arc<[Item]>>())
            .collect();
        Self { pages, len }
    }
}

impl ItemStore {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, index: usize) -> Option<&Item> {
        self.pages.get(index / PAGE)?.get(index % PAGE)
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Item> + ExactSizeIterator {
        (0..self.len).map(|i| &self[i])
    }
    pub fn to_vec(&self) -> Vec<Item> {
        self.iter().cloned().collect()
    }
}

impl Index<usize> for ItemStore {
    type Output = Item;
    fn index(&self, index: usize) -> &Item {
        &self.pages[index / PAGE][index % PAGE]
    }
}

impl IndexMut<usize> for ItemStore {
    fn index_mut(&mut self, index: usize) -> &mut Item {
        let page = &mut Arc::make_mut(&mut self.pages)[index / PAGE];
        &mut Arc::make_mut(page)[index % PAGE]
    }
}

impl<'a> IntoIterator for &'a ItemStore {
    type Item = &'a Item;
    type IntoIter = std::iter::FlatMap<
        std::slice::Iter<'a, Arc<[Item]>>,
        &'a [Item],
        fn(&'a Arc<[Item]>) -> &'a [Item],
    >;
    fn into_iter(self) -> Self::IntoIter {
        self.pages.iter().flat_map(AsRef::as_ref)
    }
}

impl PartialEq<Vec<Item>> for &ItemStore {
    fn eq(&self, other: &Vec<Item>) -> bool {
        self.iter().eq(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_views_share_unmodified_pages_and_keep_stable_indices() {
        let mut live = ItemStore::from(
            (1..=PAGE * 2 + 1)
                .map(|i| Item {
                    id: i as u64,
                    ..Item::default()
                })
                .collect::<Vec<_>>(),
        );
        let frozen = live.clone();
        assert!(Arc::ptr_eq(&live.pages, &frozen.pages));
        live[PAGE].simulated_ticks += 1;
        assert!(Arc::ptr_eq(&live.pages[0], &frozen.pages[0]));
        assert!(!Arc::ptr_eq(&live.pages[1], &frozen.pages[1]));
        assert!(Arc::ptr_eq(&live.pages[2], &frozen.pages[2]));
        assert_eq!(frozen[PAGE].simulated_ticks, 0);
        assert_eq!(live[PAGE].simulated_ticks, 1);
        assert_eq!(
            live.into_iter().map(|i| i.id).collect::<Vec<_>>(),
            (1..=live.len() as u64).collect::<Vec<_>>()
        );
        assert!(live.get(live.len()).is_none());
    }
}
