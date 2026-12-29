use crate::{Brush, Connector, End, InkStyle, Label, Node, NodeId, Paint, Sheet, Stroke};
use kurbo::{Affine, BezPath, Point, Rect, Shape};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AnnotationId(u64);

/// What an annotation is. New kinds go here, and the compiler then points out
/// every place that has to know about them.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Ink(Stroke),
    Node(Node),
    Connector(Connector),
    /// Goes below everything else, and there is one for each page at most.
    Sheet(Sheet),
}

impl Content {
    /// How to draw it, bottom to top.
    pub fn paints(&self) -> Vec<Paint> {
        match self {
            Content::Ink(s) => vec![s.paint()],
            Content::Node(n) => n.paints(),
            Content::Connector(c) => c.paints(),
            Content::Sheet(s) => s.paints(),
        }
    }

    /// Paper goes below highlights, and those below everything else.
    pub fn level(&self) -> u8 {
        match self {
            Content::Sheet(_) => 0,
            Content::Ink(s) if s.style.brush.multiplies() => 1,
            _ => 2,
        }
    }

    pub fn bounds(&self) -> Option<Rect> {
        match self {
            Content::Ink(s) => return s.bounds(),
            Content::Sheet(s) => return Some(s.place.transform_rect_bbox(s.size.to_rect())),
            Content::Node(_) | Content::Connector(_) => {}
        }
        let area = |p: &Paint| {
            let half = p.pen.map_or(0.0, |(width, _)| width / 2.0);
            p.path.bounding_box().inflate(half, half)
        };
        let paints = self.paints();
        let areas = paints.iter().filter(|p| !p.path.is_empty()).map(area);
        // Text without letters yet still has its place.
        let place = if let Content::Node(n) = self { Some(n.outline().bounding_box()) } else { None };
        areas.chain(place).reduce(|a, b| a.union(b))
    }

    pub fn touches(&self, center: Point, radius: f64) -> bool {
        match self {
            Content::Ink(s) => s.touches(center, radius),
            Content::Node(n) => n.contains(center, radius),
            Content::Connector(c) => c.touches(center, radius),
            // Paper is changed on its own, and not with a tool.
            Content::Sheet(_) => false,
        }
    }

    pub fn transformed(&self, by: Affine) -> Content {
        let scale = by.determinant().abs().sqrt();
        let grown = |label: &Option<Label>| {
            let label = label.as_ref()?;
            Some(if (scale - 1.0).abs() < 1e-9 {
                label.clone()
            } else {
                Label { text: label.text.clone(), size: label.size * scale, path: Affine::scale(scale) * label.path.clone() }
            })
        };
        match self {
            Content::Ink(s) => Content::Ink(s.transformed(by)),
            Content::Node(n) => Content::Node(Node { center: by * n.center, size: n.size * scale, label: grown(&n.label), ..n.clone() }),
            Content::Connector(c) => {
                let end = |e: End| End { at: by * e.at, ..e };
                Content::Connector(Connector { from: end(c.from), to: end(c.to), label: grown(&c.label), ..c.clone() })
            }
            Content::Sheet(_) => self.clone(),
        }
    }

    pub fn restyled(&self, change: impl Fn(InkStyle) -> InkStyle) -> Content {
        // Boxes and lines are as if drawn with a technical pen.
        let look = |color, width| {
            let new = change(InkStyle::new(Brush::Technical, color, width));
            (new.color, new.width.min(12.0))
        };
        match self {
            Content::Ink(s) => Content::Ink(s.restyled(change)),
            Content::Node(n) => {
                let (color, width) = look(n.color, n.width);
                Content::Node(Node { color, width, ..n.clone() })
            }
            Content::Connector(c) => {
                let (color, width) = look(c.color, c.width);
                Content::Connector(Connector { color, width, ..c.clone() })
            }
            Content::Sheet(_) => self.clone(),
        }
    }

    /// Whether most of it is within a closed path.
    pub fn is_inside(&self, path: &BezPath) -> bool {
        match self {
            Content::Ink(s) => s.is_inside(path),
            Content::Node(n) => path.winding(n.center) != 0,
            Content::Connector(c) => path.winding(c.from.at) != 0 && path.winding(c.to.at) != 0,
            Content::Sheet(_) => false,
        }
    }

    /// What is left after erasing a circle, or nothing if it isn't touched.
    /// Only ink can be erased in part.
    pub fn without(&self, center: Point, radius: f64) -> Option<Vec<Content>> {
        match self {
            Content::Ink(s) => Some(s.without(center, radius)?.into_iter().map(Content::Ink).collect()),
            Content::Node(_) | Content::Connector(_) | Content::Sheet(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub id: AnnotationId,
    /// Counted from zero.
    pub page: usize,
    pub content: Content,
}

/// A state in the history. Undoing back to a state gives the same revision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Revision(u64);

/// Some annotations making way for others in the same place.
#[derive(Debug)]
struct Change {
    index: usize,
    removed: Vec<Annotation>,
    added: Vec<Annotation>,
}

impl Change {
    fn swap(items: &mut Vec<Annotation>, index: usize, old: &[Annotation], new: &[Annotation]) {
        items.splice(index..index + old.len(), new.iter().cloned());
    }
}

/// What one press of undo takes back.
#[derive(Debug)]
struct Edit {
    revision: Revision,
    changes: Vec<Change>,
}

impl Edit {
    fn pages(&self) -> Vec<usize> {
        let mut pages: Vec<_> = self.changes.iter().flat_map(|c| c.removed.iter().chain(&c.added)).map(|a| a.page).collect();
        pages.sort_unstable();
        pages.dedup();
        pages
    }
}

/// The annotations made since the file was opened, bottom to top.
#[derive(Debug, Default)]
pub struct AnnotationLayer {
    items: Vec<Annotation>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    saved: Revision,
    last_id: u64,
    last_revision: u64,
    /// Never given out twice, or a line could end up at another node.
    last_node: u64,
    /// Set while changes are being grouped, and true once the last edit is
    /// the group's.
    group: Option<bool>,
}

impl AnnotationLayer {
    /// Starts with what is in the file already, which is not for undo.
    pub fn with(items: impl IntoIterator<Item = (usize, Content)>) -> Self {
        let mut layer = Self::default();
        for (page, content) in items {
            let annotation = layer.annotation(page, content);
            layer.items.push(annotation);
        }
        let ids = |c: &Content| match c {
            Content::Ink(_) | Content::Sheet(_) => vec![],
            Content::Node(n) => vec![n.id.0],
            Content::Connector(c) => [c.from, c.to].iter().filter_map(|e| Some(e.node?.0)).collect(),
        };
        layer.last_node = layer.items.iter().flat_map(|a| ids(&a.content)).max().unwrap_or(0);
        layer
    }

    pub fn iter(&self) -> impl Iterator<Item = &Annotation> {
        self.items.iter()
    }

    pub fn on_page(&self, page: usize) -> impl Iterator<Item = &Annotation> + Clone {
        self.items.iter().filter(move |a| a.page == page)
    }

    pub fn add(&mut self, page: usize, content: Content) -> AnnotationId {
        let added = self.annotation(page, content);
        let id = added.id;
        self.apply(Change { index: self.items.len(), removed: vec![], added: vec![added] });
        id
    }

    /// Puts something else in the place of an annotation, or nothing.
    pub fn replace(&mut self, id: AnnotationId, with: Vec<Content>) -> bool {
        let Some(index) = self.items.iter().position(|a| a.id == id) else { return false };
        let old = self.items[index].clone();
        let added = with.into_iter().map(|content| self.annotation(old.page, content)).collect();
        self.apply(Change { index, removed: vec![old], added });
        true
    }

    pub fn get(&self, id: AnnotationId) -> Option<&Annotation> {
        self.items.iter().find(|a| a.id == id)
    }

    /// An id for a new node.
    pub fn next_node(&mut self) -> NodeId {
        self.last_node += 1;
        NodeId(self.last_node)
    }

    /// Copies get ids of their own, and lines between copies connect those.
    /// Lines to anything else come loose.
    pub fn as_copies(&mut self, contents: Vec<Content>) -> Vec<Content> {
        let mut new = HashMap::new();
        for content in &contents {
            if let Content::Node(n) = content {
                new.insert(n.id, self.next_node());
            }
        }
        let end = |e: End| End { node: e.node.and_then(|id| new.get(&id).copied()), ..e };
        let copy = |content| match content {
            Content::Node(n) => Content::Node(Node { id: new[&n.id], ..n }),
            Content::Connector(c) => Content::Connector(Connector { from: end(c.from), to: end(c.to), ..c }),
            other => other,
        };
        contents.into_iter().map(copy).collect()
    }

    /// The paper that was put on a page, if any.
    pub fn sheet(&self, page: usize) -> Option<&Sheet> {
        self.on_page(page).find_map(|a| if let Content::Sheet(s) = &a.content { Some(s) } else { None })
    }

    /// Puts paper on pages, or takes it off, as one step for undo.
    pub fn set_sheets(&mut self, sheets: Vec<(usize, Option<Sheet>)>) {
        self.start_group();
        for (page, sheet) in sheets {
            if self.sheet(page) == sheet.as_ref() {
                continue;
            }
            let old: Vec<_> = self.on_page(page).filter(|a| matches!(a.content, Content::Sheet(_))).map(|a| a.id).collect();
            self.update(&old, |_| None);
            if let Some(sheet) = sheet {
                self.add(page, Content::Sheet(sheet));
            }
        }
        self.end_group();
    }

    /// Lets the lines on a page follow the nodes they are attached to.
    pub fn settle(&mut self, page: usize) {
        let nodes: HashMap<NodeId, Node> =
            self.on_page(page).filter_map(|a| if let Content::Node(n) = &a.content { Some((n.id, n.clone())) } else { None }).collect();
        let moved: Vec<(AnnotationId, Content)> = self
            .on_page(page)
            .filter_map(|a| {
                let Content::Connector(old) = &a.content else { return None };
                let mut new = old.clone();
                new.settle(|id| nodes.get(&id));
                (new != *old).then_some((a.id, Content::Connector(new)))
            })
            .collect();
        for (id, new) in moved {
            self.update(&[id], |_| Some(new.clone()));
        }
    }

    /// The lines that are attached to any of these nodes.
    pub fn attached(&self, ids: &[AnnotationId]) -> Vec<AnnotationId> {
        let nodes: Vec<NodeId> =
            ids.iter().filter_map(|id| if let Content::Node(n) = &self.get(*id)?.content { Some(n.id) } else { None }).collect();
        let attached = |a: &&Annotation| matches!(&a.content, Content::Connector(c) if [c.from, c.to].iter().any(|e| e.node.is_some_and(|n| nodes.contains(&n))));
        self.items.iter().filter(attached).map(|a| a.id).collect()
    }

    /// Adds several as one step for undo.
    pub fn add_all(&mut self, page: usize, contents: Vec<Content>) -> Vec<AnnotationId> {
        let added: Vec<_> = contents.into_iter().map(|content| self.annotation(page, content)).collect();
        let ids: Vec<_> = added.iter().map(|a| a.id).collect();
        if !ids.is_empty() {
            self.apply(Change { index: self.items.len(), removed: vec![], added });
        }
        ids
    }

    /// Changes or removes some annotations as one step for undo. Those that
    /// stay keep their place and their id.
    pub fn update(&mut self, ids: &[AnnotationId], change: impl Fn(&Content) -> Option<Content>) {
        let outer = self.group.is_some();
        if !outer {
            self.start_group();
        }
        for id in ids {
            let Some(index) = self.items.iter().position(|a| a.id == *id) else { continue };
            let old = self.items[index].clone();
            let added = change(&old.content).map(|content| Annotation { content, ..old.clone() }).into_iter().collect();
            self.apply(Change { index, removed: vec![old], added });
        }
        if !outer {
            self.end_group();
        }
    }

    fn annotation(&mut self, page: usize, content: Content) -> Annotation {
        self.last_id += 1;
        Annotation { id: AnnotationId(self.last_id), page, content }
    }

    /// Makes everything until `end_group` one step for undo, such as a sweep
    /// of the eraser.
    pub fn start_group(&mut self) {
        self.group = Some(false);
    }

    pub fn end_group(&mut self) {
        self.group = None;
    }

    fn apply(&mut self, change: Change) {
        Change::swap(&mut self.items, change.index, &change.removed, &change.added);
        self.redo.clear();
        self.last_revision += 1;
        let revision = Revision(self.last_revision);
        match self.undo.last_mut() {
            Some(edit) if self.group == Some(true) => {
                edit.changes.push(change);
                edit.revision = revision;
            }
            _ => self.undo.push(Edit { revision, changes: vec![change] }),
        }
        self.group = self.group.map(|_| true);
    }

    /// Returns the pages that changed.
    pub fn undo(&mut self) -> Vec<usize> {
        self.group = self.group.map(|_| false);
        let Some(edit) = self.undo.pop() else { return vec![] };
        for c in edit.changes.iter().rev() {
            Change::swap(&mut self.items, c.index, &c.added, &c.removed);
        }
        let pages = edit.pages();
        self.redo.push(edit);
        pages
    }

    /// Returns the pages that changed.
    pub fn redo(&mut self) -> Vec<usize> {
        self.group = self.group.map(|_| false);
        let Some(edit) = self.redo.pop() else { return vec![] };
        for c in &edit.changes {
            Change::swap(&mut self.items, c.index, &c.removed, &c.added);
        }
        let pages = edit.pages();
        self.undo.push(edit);
        pages
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn revision(&self) -> Revision {
        self.undo.last().map(|e| e.revision).unwrap_or_default()
    }

    /// Takes the revision that was written, since drawing may have gone on
    /// while the file was being saved.
    pub fn mark_saved(&mut self, revision: Revision) {
        self.saved = revision;
    }

    pub fn is_dirty(&self) -> bool {
        self.revision() != self.saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    fn line(y: f64) -> Content {
        let color = Color { r: 0, g: 0, b: 0 };
        let mut s = Stroke::new(InkStyle::new(Brush::Fountain, color, 1.0));
        s.push(Point::new(0.0, y), 0.5);
        s.push(Point::new(10.0, y), 0.5);
        Content::Ink(s)
    }
    fn ids(l: &AnnotationLayer) -> Vec<AnnotationId> {
        l.iter().map(|a| a.id).collect()
    }

    #[test]
    fn undo_and_redo_restore_the_order() {
        let mut l = AnnotationLayer::default();
        let [a, b, c] = [0.0, 10.0, 20.0].map(|y| l.add(0, line(y)));
        assert!(l.replace(b, vec![]) && !l.replace(b, vec![]));
        assert_eq!(ids(&l), [a, c]);
        assert_eq!(l.undo(), [0]);
        assert_eq!(ids(&l), [a, b, c]);
        l.redo();
        assert_eq!(ids(&l), [a, c]);
        while !l.undo().is_empty() {}
        assert!(ids(&l).is_empty() && !l.can_undo());
        while !l.redo().is_empty() {}
        assert_eq!(ids(&l), [a, c]);
    }

    #[test]
    fn pieces_take_the_place_of_the_whole() {
        let mut l = AnnotationLayer::default();
        let [a, b, c] = [0.0, 10.0, 20.0].map(|y| l.add(0, line(y)));
        l.replace(b, vec![line(11.0), line(12.0)]);
        let now = ids(&l);
        assert_eq!((now.len(), now[0], now[3]), (4, a, c));
        l.undo();
        assert_eq!(ids(&l), [a, b, c]);
        l.redo();
        assert_eq!(ids(&l), now);
    }

    #[test]
    fn a_group_is_one_step() {
        let mut l = AnnotationLayer::default();
        let [a, b] = [0, 4].map(|page| l.add(page, line(0.0)));
        l.start_group();
        l.replace(a, vec![line(1.0), line(2.0)]);
        let half_way = l.revision();
        l.replace(b, vec![]);
        l.end_group();
        assert_ne!(l.revision(), half_way, "saving in the middle must not count as saving all");
        assert_eq!(l.undo(), [0, 4]);
        assert_eq!(ids(&l), [a, b]);
        assert_eq!(l.redo(), [0, 4]);
        assert_eq!(l.iter().count(), 2);
        // An empty group leaves nothing to undo, and the next edit is its own.
        l.start_group();
        l.end_group();
        l.add(1, line(0.0));
        assert_eq!(l.undo(), [1]);
    }

    #[test]
    fn changing_several_is_one_step_and_keeps_their_ids() {
        let mut l = AnnotationLayer::with([(0, line(0.0)), (0, line(10.0)), (0, line(20.0))]);
        assert!(!l.is_dirty() && !l.can_undo(), "what was in the file is not a change");
        let all = ids(&l);
        l.update(&all[1..], |c| if c.touches(Point::new(5.0, 20.0), 1.0) { None } else { Some(line(99.0)) });
        assert_eq!(ids(&l), all[..2]);
        assert!(l.iter().nth(1).unwrap().content.touches(Point::new(5.0, 99.0), 1.0));
        assert_eq!(l.undo(), [0]);
        assert_eq!(ids(&l), all);
        assert!(!l.can_undo() && !l.is_dirty());
        assert_eq!(l.add_all(2, vec![line(0.0), line(1.0)]).len(), 2);
        assert_eq!(l.undo(), [2]);
        assert!(!l.can_undo());
    }

    #[test]
    fn undo_in_the_middle_of_a_group() {
        let mut l = AnnotationLayer::default();
        let a = l.add(0, line(0.0));
        l.start_group();
        l.replace(a, vec![]);
        l.undo();
        l.replace(a, vec![]);
        l.end_group();
        l.undo();
        assert_eq!(ids(&l), [a]);
    }

    #[test]
    fn lines_follow_their_nodes_in_the_same_step() {
        let mut l = AnnotationLayer::default();
        let first = l.next_node().0;
        let (nodes, lines) =
            crate::template(crate::Template::Flowchart, Point::new(300., 400.), 0.0, first, Color { r: 0, g: 0, b: 0 }, 11.0);
        for _ in 1..nodes.len() {
            l.next_node();
        }
        let ids = l.add_all(0, nodes.into_iter().map(Content::Node).chain(lines.into_iter().map(Content::Connector)).collect());
        let ends = |l: &AnnotationLayer| -> Vec<Point> {
            l.iter().filter_map(|a| if let Content::Connector(c) = &a.content { Some(c.from.at) } else { None }).collect()
        };
        l.settle(0);
        let before = ends(&l);
        assert!(l.undo().len() == 1 && !l.can_undo(), "nothing had to move");
        l.redo();
        assert_eq!(l.attached(&ids[..1]).len(), 1);
        l.start_group();
        l.update(&ids[..1], |c| Some(c.transformed(Affine::translate((200., 0.)))));
        l.settle(0);
        l.end_group();
        assert_ne!(ends(&l), before);
        l.undo();
        assert_eq!(ends(&l), before);

        // Copies are connected to each other, and not to the first ones.
        let all: Vec<Content> = l.iter().map(|a| a.content.clone()).collect();
        let copies = l.as_copies(all);
        let nodes: Vec<NodeId> = copies.iter().filter_map(|c| if let Content::Node(n) = c { Some(n.id) } else { None }).collect();
        assert!(nodes.iter().all(|n| n.0 > 5));
        for c in &copies {
            if let Content::Connector(c) = c {
                assert!(nodes.contains(&c.from.node.unwrap()) && nodes.contains(&c.to.node.unwrap()));
            }
        }
        let line = copies.iter().find(|c| matches!(c, Content::Connector(_))).cloned().unwrap();
        let Content::Connector(alone) = l.as_copies(vec![line]).remove(0) else { panic!() };
        assert!(alone.from.node.is_none() && alone.to.node.is_none());
    }

    #[test]
    fn a_page_has_one_sheet_and_getting_it_can_be_undone() {
        use crate::{Paper, Pattern};
        let sheet = |pattern| Some(Sheet { paper: Paper::new(pattern), size: crate::A4, place: Affine::IDENTITY, covers: false });
        let mut l = AnnotationLayer::with([(1, line(0.0))]);
        l.set_sheets(vec![(0, sheet(Pattern::Ruled)), (1, sheet(Pattern::Ruled))]);
        l.set_sheets(vec![(1, sheet(Pattern::Dotted))]);
        assert_eq!((l.iter().count(), l.sheet(1).unwrap().paper.pattern), (3, Pattern::Dotted));
        assert_eq!(l.undo(), [1]);
        assert_eq!(l.sheet(1).unwrap().paper.pattern, Pattern::Ruled);
        l.set_sheets(vec![(0, None), (1, None)]);
        assert_eq!(l.iter().count(), 1);
        l.set_sheets(vec![(0, None)]);
        assert_eq!(l.undo(), [0, 1], "changing nothing is not a step");
    }

    #[test]
    fn a_new_edit_ends_redo() {
        let mut l = AnnotationLayer::default();
        l.add(0, line(0.0));
        l.undo();
        l.add(3, line(0.0));
        assert!(l.redo().is_empty());
        assert_eq!(l.undo(), [3]);
    }

    #[test]
    fn dirty_follows_the_saved_state() {
        let mut l = AnnotationLayer::default();
        assert!(!l.is_dirty());
        l.add(0, line(0.0));
        let written = l.revision();
        l.add(0, line(5.0)); // drawn while saving
        l.mark_saved(written);
        assert!(l.is_dirty());
        l.undo();
        assert!(!l.is_dirty());
        // As many edits as when it was saved, but not the same ones.
        l.undo();
        l.add(0, line(9.0));
        assert!(l.is_dirty());
    }
}
