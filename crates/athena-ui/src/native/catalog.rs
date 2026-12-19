use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, VecDeque},
};
use xen::Typeface;
#[derive(Default)]
pub(super) struct Catalog {
    entries: OnceCell<Entries>,
    cache: RefCell<VecDeque<(fontdb::ID, Option<Typeface>)>>,
}
struct Entries {
    db: fontdb::Database,
    faces: Vec<(String, fontdb::ID)>,
}
impl Catalog {
    fn entries(&self) -> &Entries {
        self.entries.get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            #[cfg(target_os = "android")]
            db.load_fonts_dir("/system/fonts");
            let mut choices = BTreeMap::new();
            for face in db
                .faces()
                .filter(|f| f.index == 0 && f.style == fontdb::Style::Normal)
            {
                let Some((name, _)) = face.families.first() else {
                    continue;
                };
                let rank = face.weight.0.abs_diff(400);
                let entry = choices.entry(name.clone()).or_insert((rank, face.id));
                if rank < entry.0 {
                    *entry = (rank, face.id);
                }
            }
            let faces = choices
                .into_iter()
                .map(|(name, (_, id))| (name, id))
                .collect();
            Entries { db, faces }
        })
    }
    pub fn len(&self) -> usize {
        self.entries().faces.len()
    }
    pub fn name(&self, index: usize) -> &str {
        &self.entries().faces[index].0
    }
    pub fn get(&self, name: &str) -> Option<Typeface> {
        let entries = self.entries();
        let index = entries
            .faces
            .binary_search_by(|(family, _)| family.as_str().cmp(name))
            .ok()?;
        let id = entries.faces[index].1;
        // Five visible rows, one clipped row and the current selection. Never
        // retain an entire system font collection after scrolling through it.
        let mut cache = self.cache.borrow_mut();
        let font = if let Some(index) = cache.iter().position(|(key, _)| *key == id) {
            cache.remove(index)?.1
        } else {
            entries
                .db
                .with_face_data(id, |data, _| Typeface::new(data).ok())
                .flatten()
        };
        cache.push_front((id, font.clone()));
        cache.truncate(8);
        font
    }
}
