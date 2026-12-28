use crate::term::BufWrite as _;

#[derive(Clone, Debug)]
pub struct Grid {
    size: Size,
    pos: Pos,
    saved_pos: Pos,
    /// The last column was just written: the next printable character wraps first. The
    /// column stays on the last cell (xterm, alacritty `input_needs_wrap`, ghostty
    /// `pending_wrap`), so `pos.col < size.cols` always holds and this is only ever `true`
    /// when `pos.col == size.cols - 1`.
    pending_wrap: bool,
    saved_pending_wrap: bool,
    rows: Vec<crate::row::Row>,
    scroll_top: u16,
    scroll_bottom: u16,
    origin_mode: bool,
    saved_origin_mode: bool,
    scrollback: std::collections::VecDeque<crate::row::Row>,
    scrollback_len: usize,
    scrollback_offset: usize,
    /// Rows a full history has let go of. Counting them gives every row a number of its own, see [`Grid::top_row`].
    forgotten: u64,
    /// Drawing rows changed since the last [`Grid::take_damage`]; see [`Damage`].
    damage: Damage,
}

/// Which visible rows changed since the damage was last taken.
///
/// Row 0 is the top of what the screen shows, a scrolled-back history view included. `all` covers structural changes
/// (resize, reflow, history replacement, a moved scrollback view, a fresh grid) where every row must be treated as new.
/// Damage is conservative: a marked row may be unchanged, an unmarked row is guaranteed identical to the last time damage
/// was taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage {
    all: bool,
    words: Vec<u64>,
}

impl Damage {
    /// True when every row must be treated as changed.
    #[must_use]
    pub fn all(&self) -> bool {
        self.all
    }

    /// True when nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.all && self.words.iter().all(|word| *word == 0)
    }

    /// True when `row` may have changed.
    #[must_use]
    pub fn contains(&self, row: u16) -> bool {
        self.all
            || self
                .words
                .get(usize::from(row) / 64)
                .is_some_and(|word| word & (1 << (row % 64)) != 0)
    }

    /// The marked rows below `rows`, in order (every row when `all`).
    pub fn rows(&self, rows: u16) -> impl Iterator<Item = u16> + '_ {
        (0..rows).filter(move |row| self.contains(*row))
    }

    fn mark(&mut self, row: u16) {
        let word = usize::from(row) / 64;
        if self.words.len() <= word {
            self.words.resize(word + 1, 0);
        }
        self.words[word] |= 1 << (row % 64);
    }

    fn mark_range(&mut self, first: u16, last: u16) {
        for row in first..=last {
            self.mark(row);
        }
    }
}

impl Grid {
    pub fn new(size: Size, scrollback_len: usize) -> Self {
        Self {
            size,
            pos: Pos::default(),
            saved_pos: Pos::default(),
            pending_wrap: false,
            saved_pending_wrap: false,
            rows: vec![],
            scroll_top: 0,
            scroll_bottom: size.rows - 1,
            origin_mode: false,
            saved_origin_mode: false,
            scrollback: std::collections::VecDeque::new(),
            scrollback_len,
            scrollback_offset: 0,
            forgotten: 0,
            damage: Damage {
                all: true,
                words: Vec::new(),
            },
        }
    }

    /// The visible rows changed since the last call, leaving the grid undamaged. Damage is recorded on drawing rows; while
    /// the view is scrolled back, drawing row `r` is shown at visible row `r + offset` (rows pushed below the view are
    /// not shown). Any change of the offset itself damages every row, so one offset holds for the whole interval.
    pub fn take_damage(&mut self) -> Damage {
        let damage = std::mem::take(&mut self.damage);
        let offset = self.scrollback_offset;
        if damage.all || offset == 0 {
            return damage;
        }
        let mut visible = Damage::default();
        for row in damage.rows(self.size.rows) {
            if let Some(shown) = usize::from(row)
                .checked_add(offset)
                .filter(|shown| *shown < usize::from(self.size.rows))
            {
                visible.mark(u16::try_from(shown).expect("below the row count, which is a u16"));
            }
        }
        visible
    }

    /// Marks every row changed (a structural change, or the grid became the one being shown).
    pub fn damage_all(&mut self) {
        self.damage.all = true;
    }
    pub fn clear_pending_wrap(&mut self) {
        self.pending_wrap = false;
    }

    pub fn allocate_rows(&mut self) {
        if self.rows.is_empty() {
            self.damage.all = true;
            self.rows.extend(
                std::iter::repeat_with(|| crate::row::Row::new(self.size.cols))
                    .take(usize::from(self.size.rows)),
            );
        }
    }

    fn new_row(&self) -> crate::row::Row {
        crate::row::Row::new(self.size.cols)
    }

    pub fn clear(&mut self) {
        self.pos = Pos::default();
        self.saved_pos = Pos::default();
        self.pending_wrap = false;
        self.saved_pending_wrap = false;
        for row in self.drawing_rows_mut() {
            row.clear(crate::attrs::Attrs::default());
        }
        self.scroll_top = 0;
        self.scroll_bottom = self.size.rows - 1;
        self.origin_mode = false;
        self.saved_origin_mode = false;
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn set_size(&mut self, size: Size) {
        self.damage.all = true;
        if size.cols != self.size.cols {
            for row in &mut self.rows {
                row.wrap(false);
            }
        }

        if self.scroll_bottom == self.size.rows - 1 {
            self.scroll_bottom = size.rows - 1;
        }

        self.size = size;
        for row in &mut self.rows {
            row.resize(size.cols, crate::Cell::new());
        }
        self.rows.resize(usize::from(size.rows), self.new_row());

        if self.scroll_bottom >= size.rows {
            self.scroll_bottom = size.rows - 1;
        }
        if self.scroll_bottom < self.scroll_top {
            self.scroll_top = 0;
        }

        self.row_clamp_top(false);
        self.row_clamp_bottom(false);
        self.col_clamp();

        if self.saved_pos.row > self.size.rows - 1 {
            self.saved_pos.row = self.size.rows - 1;
        }
        if self.saved_pos.col > self.size.cols - 1 {
            self.saved_pos.col = self.size.cols - 1;
        }

        // A pending wrap only makes sense on the last column. When the screen grew the old
        // last cell is no longer the margin, so the cursor steps onto the next column the way
        // xterm and ghostty do; when it shrank the clamped cursor is on the new last column
        // and keeps the state.
        if self.pending_wrap && self.pos.col != self.size.cols - 1 {
            self.pending_wrap = false;
            self.pos.col += 1;
        }
        if self.saved_pending_wrap && self.saved_pos.col != self.size.cols - 1 {
            self.saved_pending_wrap = false;
            self.saved_pos.col += 1;
        }
    }

    /// The IME changes height without changing columns. Keep the live tail
    /// and move whole rows, including their wrap flags and cell attributes.
    fn resize_height(&mut self, height: u16) {
        if height < self.size.rows {
            let used = self
                .rows
                .iter()
                .rposition(|row| {
                    (0..row.cols()).any(|col| row.get(col).is_some_and(crate::Cell::has_contents))
                })
                .unwrap_or(0)
                .max(usize::from(self.pos.row))
                .max(usize::from(self.saved_pos.row))
                + 1;
            // Discard unused space below the output before scrolling any text.
            let moved = used.saturating_sub(usize::from(height));
            self.scrollback.extend(self.rows.drain(..moved));
            let excess = self.scrollback.len().saturating_sub(self.scrollback_len);
            self.scrollback.drain(..excess);
            self.forgotten += excess as u64;
            if self.scrollback_offset != 0 {
                self.scrollback_offset =
                    (self.scrollback_offset + moved).min(self.scrollback.len());
            }
            let moved = u16::try_from(moved).expect("bounded by grid height");
            self.pos.row = self.pos.row.saturating_sub(moved);
            self.saved_pos.row = self.saved_pos.row.saturating_sub(moved);
        } else if height > self.size.rows {
            let moved = usize::from(height - self.size.rows).min(self.scrollback.len());
            let start = self.scrollback.len() - moved;
            self.rows.splice(..0, self.scrollback.drain(start..));
            self.scrollback_offset = self.scrollback_offset.saturating_sub(moved);
            let moved = u16::try_from(moved).expect("bounded by grid height");
            self.pos.row += moved;
            self.saved_pos.row += moved;
        }
    }

    /// Rewrap logical normal-screen lines without dropping cells or their attributes.
    ///
    /// The rewrap works on positions where a column equal to the width means "just after the
    /// last cell". The pending-wrap flag is converted to that form before the rewrap and
    /// derived again from the final position afterwards, the way alacritty does it
    /// (`grow_columns`/`shrink_columns`).
    pub fn reflow(&mut self, size: Size) {
        if size.cols == self.size.cols || self.rows.is_empty() {
            if !self.rows.is_empty() && !self.scroll_region_active() && self.scrollback_len > 0 {
                self.resize_height(size.rows);
            }
            self.set_size(size);
            return;
        }
        let old_cols = self.size.cols;
        if self.pending_wrap {
            self.pending_wrap = false;
            self.pos.col = old_cols;
        }
        if self.saved_pending_wrap {
            self.saved_pending_wrap = false;
            self.saved_pos.col = old_cols;
        }
        self.reflow_positions(size);
        // A position past the last cell of the new width is the pending state again.
        if self.pos.col >= size.cols {
            self.pos.col = size.cols - 1;
            self.pending_wrap = true;
        }
        if self.saved_pos.col >= size.cols {
            self.saved_pos.col = size.cols - 1;
            self.saved_pending_wrap = true;
        }
    }

    /// The rewrap itself, expressed with the one-past-the-end column convention.
    fn reflow_positions(&mut self, size: Size) {
        self.damage.all = true;
        let source: Vec<_> = self.scrollback.iter().chain(&self.rows).cloned().collect();
        let cursor_row = self.scrollback.len() + usize::from(self.pos.row);
        let saved_row = self.scrollback.len() + usize::from(self.saved_pos.row);
        let last_used = source
            .iter()
            .rposition(|row| {
                (0..row.cols()).any(|c| row.get(c).is_some_and(crate::Cell::has_contents))
            })
            .unwrap_or(cursor_row)
            .max(cursor_row)
            .max(saved_row);
        let mut output: Vec<crate::row::Row> = Vec::new();
        let mut current = crate::row::Row::new(size.cols);
        let mut column = 0u16;
        let mut cursor = None;
        let mut saved = None;
        for (r, row) in source.iter().enumerate().take(last_used + 1) {
            let mut used = if row.wrapped() {
                row.cols()
            } else {
                (0..row.cols())
                    .rfind(|c| {
                        row.get(*c)
                            .is_some_and(|cell| cell.has_contents() || cell.is_wide_continuation())
                    })
                    .map_or(0, |c| c + 1)
            };
            if r == cursor_row {
                used = used.max(self.pos.col.min(row.cols()));
            }
            if r == saved_row {
                used = used.max(self.saved_pos.col.min(row.cols()));
            }
            let mut c = 0;
            while c < used {
                let cell = row.get(c).unwrap();
                let width = if cell.is_wide() { 2 } else { 1 };
                if column + width > size.cols {
                    current.wrap(true);
                    output.push(current);
                    current = crate::row::Row::new(size.cols);
                    column = 0;
                }
                if r == cursor_row && c == self.pos.col {
                    cursor = Some((output.len(), column));
                }
                if r == saved_row && c == self.saved_pos.col {
                    saved = Some((output.len(), column));
                }
                if width <= size.cols {
                    *current.get_mut(column).unwrap() = cell.clone();
                    if width == 2 {
                        if let Some(next) = row.get(c + 1) {
                            *current.get_mut(column + 1).unwrap() = next.clone();
                        }
                    }
                    column += width;
                }
                c += width;
            }
            if r == cursor_row && cursor.is_none() {
                cursor = Some((output.len(), column));
            }
            if r == saved_row && saved.is_none() {
                saved = Some((output.len(), column));
            }
            if !row.wrapped() {
                current.wrap(false);
                output.push(current);
                current = crate::row::Row::new(size.cols);
                column = 0;
            }
        }
        if column > 0 {
            output.push(current);
        }
        let screen_start = output.len().saturating_sub(usize::from(size.rows));
        self.scrollback = output[..screen_start]
            .iter()
            .skip(screen_start.saturating_sub(self.scrollback_len))
            .cloned()
            .collect();
        self.rows = output[screen_start..].to_vec();
        self.rows
            .resize_with(usize::from(size.rows), || crate::row::Row::new(size.cols));
        let map = |(r, c): (usize, u16)| Pos {
            row: u16::try_from(
                r.saturating_sub(screen_start)
                    .min(usize::from(size.rows - 1)),
            )
            .expect("clamped to a row index that fits u16"),
            col: c.min(size.cols),
        };
        self.pos = map(cursor.unwrap_or((screen_start, 0)));
        self.saved_pos = map(saved.unwrap_or((screen_start, 0)));
        self.size = size;
        self.scroll_top = 0;
        self.scroll_bottom = size.rows - 1;
        self.scrollback_offset = self.scrollback_offset.min(self.scrollback.len());
    }
    #[must_use]
    pub fn history_len(&self) -> usize {
        self.scrollback.len()
    }
    /// The number of the row at the top of the view. A row keeps its number while others come below it and while the view
    /// moves, until the width changes or the history is replaced.
    pub fn top_row(&self) -> u64 {
        self.forgotten + (self.scrollback.len() - self.scrollback_offset) as u64
    }
    /// The rows that are kept, the history first, from the one with this number on. None once that one is forgotten.
    pub fn rows_from(&self, number: u64) -> impl Iterator<Item = &crate::row::Row> {
        let kept = number.checked_sub(self.forgotten);
        let first = kept.and_then(|at| usize::try_from(at).ok());
        let rows = self.scrollback.iter().chain(&self.rows);
        rows.skip(first.unwrap_or(usize::MAX))
    }
    #[must_use]
    pub fn history_cell(&self, row: usize, col: u16) -> Option<&crate::Cell> {
        self.scrollback.get(row)?.get(col)
    }
    #[must_use]
    pub fn history_wrapped(&self, row: usize) -> bool {
        self.scrollback
            .get(row)
            .is_some_and(crate::row::Row::wrapped)
    }
    pub fn replace_history(&mut self, rows: Vec<(Vec<crate::Cell>, bool)>) {
        self.scrollback = rows
            .into_iter()
            .rev()
            .take(self.scrollback_len)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|(cells, wrapped)| {
                let mut row = crate::row::Row::new(self.size.cols);
                for (c, cell) in cells
                    .into_iter()
                    .take(usize::from(self.size.cols))
                    .enumerate()
                {
                    *row.get_mut(
                        u16::try_from(c).expect("taken at most size.cols cells, which fits u16"),
                    )
                    .unwrap() = cell;
                }
                row.wrap(wrapped);
                row
            })
            .collect();
        if self.scrollback_offset != 0 {
            self.damage.all = true;
        }
        self.scrollback_offset = 0;
    }

    pub fn pos(&self) -> Pos {
        self.pos
    }

    pub(crate) fn pending_wrap(&self) -> bool {
        self.pending_wrap
    }

    pub fn set_pos(&mut self, mut pos: Pos) {
        if self.origin_mode {
            pos.row = pos.row.saturating_add(self.scroll_top);
        }
        self.pos = pos;
        self.pending_wrap = false;
        self.row_clamp_top(self.origin_mode);
        self.row_clamp_bottom(self.origin_mode);
        self.col_clamp();
    }

    pub fn save_cursor(&mut self) {
        self.saved_pos = self.pos;
        self.saved_pending_wrap = self.pending_wrap;
        self.saved_origin_mode = self.origin_mode;
    }

    pub fn restore_cursor(&mut self) {
        self.pos = self.saved_pos;
        self.pending_wrap = self.saved_pending_wrap;
        self.origin_mode = self.saved_origin_mode;
    }

    pub fn visible_rows(&self) -> impl Iterator<Item = &crate::row::Row> {
        let scrollback_len = self.scrollback.len();
        let rows_len = self.rows.len();
        self.scrollback
            .iter()
            .skip(scrollback_len - self.scrollback_offset)
            // when scrollback_offset > rows_len (e.g. rows = 3,
            // scrollback_len = 10, offset = 9) the skip(10 - 9)
            // will take 9 rows instead of 3. we need to set
            // the upper bound to rows_len (e.g. 3)
            .take(rows_len)
            // same for rows_len - scrollback_offset (e.g. 3 - 9).
            // it'll panic with overflow. we have to saturate the subtraction.
            .chain(
                self.rows
                    .iter()
                    .take(rows_len.saturating_sub(self.scrollback_offset)),
            )
    }

    pub fn drawing_rows(&self) -> impl Iterator<Item = &crate::row::Row> {
        self.rows.iter()
    }

    /// Every drawing row, all marked damaged.
    pub fn drawing_rows_mut(&mut self) -> impl Iterator<Item = &mut crate::row::Row> {
        self.damage.all = true;
        self.rows.iter_mut()
    }

    pub fn visible_row(&self, row: u16) -> Option<&crate::row::Row> {
        self.visible_rows().nth(usize::from(row))
    }

    pub fn drawing_row(&self, row: u16) -> Option<&crate::row::Row> {
        self.drawing_rows().nth(usize::from(row))
    }

    /// One drawing row, marked damaged.
    pub fn drawing_row_mut(&mut self, row: u16) -> Option<&mut crate::row::Row> {
        let found = self.rows.get_mut(usize::from(row))?;
        self.damage.mark(row);
        Some(found)
    }

    pub fn current_row_mut(&mut self) -> &mut crate::row::Row {
        self.drawing_row_mut(self.pos.row)
            // we assume self.pos.row is always valid
            .unwrap()
    }

    pub fn visible_cell(&self, pos: Pos) -> Option<&crate::Cell> {
        self.visible_row(pos.row).and_then(|r| r.get(pos.col))
    }

    pub fn drawing_cell(&self, pos: Pos) -> Option<&crate::Cell> {
        self.drawing_row(pos.row).and_then(|r| r.get(pos.col))
    }

    pub fn drawing_cell_mut(&mut self, pos: Pos) -> Option<&mut crate::Cell> {
        self.drawing_row_mut(pos.row)
            .and_then(|r| r.get_mut(pos.col))
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback_len
    }

    pub fn scrollback(&self) -> usize {
        self.scrollback_offset
    }

    pub fn set_scrollback(&mut self, rows: usize) {
        let offset = rows.min(self.scrollback.len());
        if offset != self.scrollback_offset {
            self.damage.all = true;
        }
        self.scrollback_offset = offset;
    }

    pub fn write_contents(&self, contents: &mut String) {
        let mut wrapping = false;
        for row in self.visible_rows() {
            row.write_contents(contents, 0, self.size.cols, wrapping);
            if !row.wrapped() {
                contents.push('\n');
            }
            wrapping = row.wrapped();
        }

        while contents.ends_with('\n') {
            contents.truncate(contents.len() - 1);
        }
    }

    pub fn write_contents_formatted(&self, contents: &mut Vec<u8>) -> crate::attrs::Attrs {
        crate::term::ClearAttrs.write_buf(contents);
        crate::term::ClearScreen.write_buf(contents);

        let mut prev_attrs = crate::attrs::Attrs::default();
        let mut prev_pos = Pos::default();
        let mut wrapping = false;
        for (i, row) in self.visible_rows().enumerate() {
            // we limit the number of cols to a u16 (see Size), so
            // visible_rows() can never return more rows than will fit
            let i = i.try_into().unwrap();
            let (new_pos, new_attrs) = row.write_contents_formatted(
                contents,
                0,
                self.size.cols,
                i,
                wrapping,
                Some(prev_pos),
                Some(prev_attrs),
            );
            prev_pos = new_pos;
            prev_attrs = new_attrs;
            wrapping = row.wrapped();
        }

        self.write_cursor_position_formatted(contents, Some(prev_pos), Some(prev_attrs));

        prev_attrs
    }

    pub fn write_contents_diff(
        &self,
        contents: &mut Vec<u8>,
        prev: &Self,
        mut prev_attrs: crate::attrs::Attrs,
    ) -> crate::attrs::Attrs {
        let mut prev_pos = prev.pos;
        let mut wrapping = false;
        let mut prev_wrapping = false;
        for (i, (row, prev_row)) in self.visible_rows().zip(prev.visible_rows()).enumerate() {
            // we limit the number of cols to a u16 (see Size), so
            // visible_rows() can never return more rows than will fit
            let i = i.try_into().unwrap();
            let (new_pos, new_attrs) = row.write_contents_diff(
                contents,
                prev_row,
                0,
                self.size.cols,
                i,
                wrapping,
                prev_wrapping,
                prev_pos,
                prev_attrs,
            );
            prev_pos = new_pos;
            prev_attrs = new_attrs;
            wrapping = row.wrapped();
            prev_wrapping = prev_row.wrapped();
        }

        self.write_cursor_position_formatted(contents, Some(prev_pos), Some(prev_attrs));

        prev_attrs
    }

    pub fn write_cursor_position_formatted(
        &self,
        contents: &mut Vec<u8>,
        prev_pos: Option<Pos>,
        prev_attrs: Option<crate::attrs::Attrs>,
    ) {
        let prev_attrs = prev_attrs.unwrap_or_default();
        let to = |contents: &mut Vec<u8>, pos: Pos| match prev_pos {
            Some(prev) => crate::term::MoveFromTo::new(prev, pos).write_buf(contents),
            None => crate::term::MoveTo::new(pos).write_buf(contents),
        };
        // The relative move is only safe when the pen is known to be where the diff left it.
        // Arming the pending wrap writes a character and erases it in place, so a pen that is
        // off by a line (after the newlines a diff emits) would corrupt another row. Absolute
        // positioning does not depend on where the pen is.
        let absolute =
            |contents: &mut Vec<u8>, pos: Pos| crate::term::MoveTo::new(pos).write_buf(contents);
        // The only way a stream can reach the pending-wrap state is by drawing a character
        // in the last column, so that is how it is recreated on replay. The cursor already
        // sits on the last column; the character is written again to arm the state.
        if self.pending_wrap {
            let mut pos = self.pos;
            if self
                .drawing_cell(pos)
                .is_some_and(crate::Cell::is_wide_continuation)
            {
                pos.col = pos.col.saturating_sub(1);
            }
            let Some(cell) = self.drawing_cell(pos) else {
                to(contents, self.pos);
                return;
            };
            absolute(contents, pos);
            if cell.has_contents() {
                cell.attrs().write_escape_code_diff(contents, &prev_attrs);
                contents.extend(cell.contents().as_bytes());
            } else {
                // An empty last cell cannot be rewritten without giving it content, so a
                // blank is drawn to arm the state and then erased in place. The cell keeps
                // its drawing attributes (background colour) throughout.
                contents.push(b' ');
                cell.attrs().write_escape_code_diff(contents, &prev_attrs);
                crate::term::SaveCursor.write_buf(contents);
                crate::term::Backspace.write_buf(contents);
                crate::term::EraseChar::new(1).write_buf(contents);
                crate::term::RestoreCursor.write_buf(contents);
            }
            prev_attrs.write_escape_code_diff(contents, cell.attrs());
        } else {
            to(contents, self.pos);
        }
    }

    pub fn erase_all(&mut self, attrs: crate::attrs::Attrs) {
        self.pending_wrap = false;
        for row in self.drawing_rows_mut() {
            row.clear(attrs);
        }
    }

    pub fn erase_all_forward(&mut self, attrs: crate::attrs::Attrs) {
        self.pending_wrap = false;
        let pos = self.pos;
        if pos.row + 1 < self.size.rows {
            self.damage.mark_range(pos.row + 1, self.size.rows - 1);
        }
        for row in self.rows.iter_mut().skip(usize::from(pos.row) + 1) {
            row.clear(attrs);
        }

        self.erase_row_forward(attrs);
    }

    pub fn erase_all_backward(&mut self, attrs: crate::attrs::Attrs) {
        self.pending_wrap = false;
        let pos = self.pos;
        if pos.row > 0 {
            self.damage.mark_range(0, pos.row - 1);
        }
        for row in self.rows.iter_mut().take(usize::from(pos.row)) {
            row.clear(attrs);
        }

        self.erase_row_backward(attrs);
    }

    pub fn erase_row(&mut self, attrs: crate::attrs::Attrs) {
        self.pending_wrap = false;
        self.current_row_mut().clear(attrs);
    }

    pub fn erase_row_forward(&mut self, attrs: crate::attrs::Attrs) {
        if self.pending_wrap {
            return;
        }
        let size = self.size;
        let pos = self.pos;
        let row = self.current_row_mut();
        for col in pos.col..size.cols {
            row.erase(col, attrs);
        }
    }

    pub fn erase_row_backward(&mut self, attrs: crate::attrs::Attrs) {
        self.pending_wrap = false;
        let size = self.size;
        let pos = self.pos;
        let row = self.current_row_mut();
        for col in 0..=pos.col.min(size.cols - 1) {
            row.erase(col, attrs);
        }
    }

    pub fn insert_cells(&mut self, count: u16) {
        self.pending_wrap = false;
        let size = self.size;
        let pos = self.pos;
        let wide = pos.col < size.cols
            && self
                .drawing_cell(pos)
                // we assume self.pos.row is always valid, and we know we are
                // not off the end of a row because we just checked pos.col <
                // size.cols
                .unwrap()
                .is_wide_continuation();
        let row = self.current_row_mut();
        for _ in 0..count {
            if wide {
                row.get_mut(pos.col).unwrap().set_wide_continuation(false);
            }
            row.insert(pos.col, crate::Cell::new());
            if wide {
                row.get_mut(pos.col).unwrap().set_wide_continuation(true);
            }
        }
        row.truncate(size.cols);
    }

    pub fn delete_cells(&mut self, count: u16) {
        let size = self.size;
        let pos = self.pos;
        let row = self.current_row_mut();
        for _ in 0..(count.min(size.cols - pos.col)) {
            row.remove(pos.col);
        }
        row.resize(size.cols, crate::Cell::new());
    }

    pub fn erase_cells(&mut self, count: u16, attrs: crate::attrs::Attrs) {
        let size = self.size;
        let pos = self.pos;
        let row = self.current_row_mut();
        for col in pos.col..((pos.col.saturating_add(count)).min(size.cols)) {
            row.erase(col, attrs);
        }
    }

    /// Inserts blank lines at the cursor row. As ECMA-48 (IL) and xterm define it, the cursor
    /// returns to the first column and the pending wrap is cleared.
    pub fn insert_lines(&mut self, count: u16) {
        // Outside the scrolling region the command is ignored and the cursor stays put.
        if !self.in_scroll_region() {
            return;
        }
        self.pending_wrap = false;
        self.pos.col = 0;
        let room = self.scroll_bottom - self.pos.row + 1;
        if count > 0 {
            self.damage.mark_range(self.pos.row, self.scroll_bottom);
        }
        for _ in 0..count.min(room) {
            self.rows.remove(usize::from(self.scroll_bottom));
            self.rows.insert(usize::from(self.pos.row), self.new_row());
            // self.scroll_bottom is maintained to always be a valid row
            self.rows[usize::from(self.scroll_bottom)].wrap(false);
        }
    }

    /// Deletes lines at the cursor row. Like IL, it returns the cursor to the first column.
    pub fn delete_lines(&mut self, count: u16) {
        // Outside the scrolling region the command is ignored and the cursor stays put.
        if !self.in_scroll_region() {
            return;
        }
        self.pending_wrap = false;
        self.pos.col = 0;
        let room = self.scroll_bottom - self.pos.row + 1;
        if count > 0 {
            self.damage.mark_range(self.pos.row, self.scroll_bottom);
        }
        for _ in 0..count.min(room) {
            self.rows
                .insert(usize::from(self.scroll_bottom) + 1, self.new_row());
            self.rows.remove(usize::from(self.pos.row));
        }
    }

    pub fn scroll_up(&mut self, count: u16) {
        let offset = self.scrollback_offset;
        if count > 0 {
            self.damage.mark_range(self.scroll_top, self.scroll_bottom);
        }
        for _ in 0..(count.min(self.size.rows - self.scroll_top)) {
            self.rows
                .insert(usize::from(self.scroll_bottom) + 1, self.new_row());
            let removed = self.rows.remove(usize::from(self.scroll_top));
            if self.scrollback_len > 0 && !self.scroll_region_active() {
                self.scrollback.push_back(removed);
                while self.scrollback.len() > self.scrollback_len {
                    self.scrollback.pop_front();
                    self.forgotten += 1;
                }
                if self.scrollback_offset > 0 {
                    self.scrollback_offset = self.scrollback.len().min(self.scrollback_offset + 1);
                }
            }
        }
        // A scrolled-back view shows history rows, which moved (or were dropped from the front of a full history).
        if offset != 0 || self.scrollback_offset != 0 {
            self.damage.all = true;
        }
    }

    pub fn scroll_down(&mut self, count: u16) {
        if count > 0 {
            self.damage.mark_range(self.scroll_top, self.scroll_bottom);
        }
        for _ in 0..count {
            self.rows.remove(usize::from(self.scroll_bottom));
            self.rows
                .insert(usize::from(self.scroll_top), self.new_row());
            // self.scroll_bottom is maintained to always be a valid row
            self.rows[usize::from(self.scroll_bottom)].wrap(false);
        }
    }

    pub fn set_scroll_region(&mut self, top: u16, bottom: u16) {
        let bottom = bottom.min(self.size().rows - 1);
        if top < bottom {
            self.scroll_top = top;
            self.scroll_bottom = bottom;
        } else {
            self.scroll_top = 0;
            self.scroll_bottom = self.size().rows - 1;
        }
        self.pos.row = self.scroll_top;
        self.pos.col = 0;
        self.pending_wrap = false;
    }

    fn in_scroll_region(&self) -> bool {
        self.pos.row >= self.scroll_top && self.pos.row <= self.scroll_bottom
    }

    fn scroll_region_active(&self) -> bool {
        self.scroll_top != 0 || self.scroll_bottom != self.size.rows - 1
    }

    pub fn set_origin_mode(&mut self, mode: bool) {
        self.origin_mode = mode;
        self.set_pos(Pos { row: 0, col: 0 });
    }

    pub fn row_inc_clamp(&mut self, count: u16) {
        self.pending_wrap = false;
        let in_scroll_region = self.in_scroll_region();
        self.pos.row = self.pos.row.saturating_add(count);
        self.row_clamp_bottom(in_scroll_region);
    }

    pub fn row_inc_scroll(&mut self, count: u16) -> u16 {
        self.pending_wrap = false;
        let in_scroll_region = self.in_scroll_region();
        self.pos.row = self.pos.row.saturating_add(count);
        let lines = self.row_clamp_bottom(in_scroll_region);
        if in_scroll_region {
            self.scroll_up(lines);
            lines
        } else {
            0
        }
    }

    pub fn row_dec_clamp(&mut self, count: u16) {
        self.pending_wrap = false;
        let in_scroll_region = self.in_scroll_region();
        self.pos.row = self.pos.row.saturating_sub(count);
        self.row_clamp_top(in_scroll_region);
    }

    pub fn row_dec_scroll(&mut self, count: u16) {
        self.pending_wrap = false;
        let in_scroll_region = self.in_scroll_region();
        // need to account for clamping by both row_clamp_top and by
        // saturating_sub
        let extra_lines = count.saturating_sub(self.pos.row);
        self.pos.row = self.pos.row.saturating_sub(count);
        let lines = self.row_clamp_top(in_scroll_region);
        self.scroll_down(lines + extra_lines);
    }

    pub fn row_set(&mut self, i: u16) {
        self.pending_wrap = false;
        self.pos.row = i;
        self.row_clamp();
    }

    /// Advances the cursor after a character was drawn. Reaching the last column does not
    /// move the cursor past it: the column stays and the wrap is remembered instead.
    pub fn col_advance(&mut self, count: u16) {
        let next = self.pos.col.saturating_add(count);
        if next >= self.size.cols {
            self.pos.col = self.size.cols - 1;
            self.pending_wrap = true;
        } else {
            self.pos.col = next;
        }
    }

    pub fn col_inc_clamp(&mut self, count: u16) {
        self.pending_wrap = false;
        self.pos.col = self.pos.col.saturating_add(count);
        self.col_clamp();
    }

    /// Moves left. Leaving the pending state counts as one step, as in xterm and ghostty.
    pub fn col_dec(&mut self, count: u16) {
        let mut count = count;
        if self.pending_wrap {
            self.pending_wrap = false;
            count = count.saturating_sub(1);
        }
        self.pos.col = self.pos.col.saturating_sub(count);
    }

    /// Horizontal tab. At the margin with a pending wrap it behaves like a line break.
    pub fn col_tab(&mut self) {
        if self.pending_wrap {
            self.pending_wrap = false;
            self.pos.col = 0;
            self.row_inc_scroll(1);
            return;
        }
        self.pos.col -= self.pos.col % 8;
        self.pos.col += 8;
        self.col_clamp();
    }

    pub fn col_set(&mut self, i: u16) {
        self.pending_wrap = false;
        self.pos.col = i;
        self.col_clamp();
    }

    pub fn col_wrap(&mut self, width: u16, wrap: bool) {
        if self.pending_wrap || self.pos.col > self.size.cols - width {
            // Attyx keeps the cursor *on* the last cell at the margin. The
            // caller's overflow check alone misses a delayed soft wrap.
            let wrap = self.pending_wrap || wrap;
            self.pending_wrap = false;
            let mut prev_pos = self.pos;
            self.pos.col = 0;
            let scrolled = self.row_inc_scroll(1);
            prev_pos.row -= scrolled;
            let new_pos = self.pos;
            self.drawing_row_mut(prev_pos.row)
                // we assume self.pos.row is always valid, and so prev_pos.row
                // must be valid because it is always less than or equal to
                // self.pos.row
                .unwrap()
                .wrap(wrap && prev_pos.row + 1 == new_pos.row);
        }
    }

    fn row_clamp_top(&mut self, limit_to_scroll_region: bool) -> u16 {
        if limit_to_scroll_region && self.pos.row < self.scroll_top {
            let rows = self.scroll_top - self.pos.row;
            self.pos.row = self.scroll_top;
            rows
        } else {
            0
        }
    }

    fn row_clamp_bottom(&mut self, limit_to_scroll_region: bool) -> u16 {
        let bottom = if limit_to_scroll_region {
            self.scroll_bottom
        } else {
            self.size.rows - 1
        };
        if self.pos.row > bottom {
            let rows = self.pos.row - bottom;
            self.pos.row = bottom;
            rows
        } else {
            0
        }
    }

    fn row_clamp(&mut self) {
        if self.pos.row > self.size.rows - 1 {
            self.pos.row = self.size.rows - 1;
        }
    }

    fn col_clamp(&mut self) {
        if self.pos.col > self.size.cols - 1 {
            self.pos.col = self.size.cols - 1;
        }
    }
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Pos {
    pub row: u16,
    pub col: u16,
}
