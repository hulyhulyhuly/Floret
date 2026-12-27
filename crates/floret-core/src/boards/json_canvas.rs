//! JSON Canvas 1.0 (<https://jsoncanvas.org/spec/1.0/>), an open format for notes on a
//! plane that Obsidian and other programs read and write.
//!
//! This module is the format and what it has in common with a [`Board`];
//! [`crate::storage`] does the files.

use std::collections::HashMap;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use super::{Area, Board, CardSide, facing_sides, shortened};
use crate::links::{LinkedPair, MAX_LABEL_CHARS};
use crate::model::{NoteColor, NoteId};
use crate::storage::{deserialize_leniently, strip_bom};

/// The file extension of the format.
pub(crate) const EXTENSION: &str = "canvas";

/// The six colors that have a number in the format, and what is closest to our other
/// ready-made ones.
const COLORS: [(NoteColor, &str); 12] = [
    (NoteColor::Red, "1"),
    (NoteColor::Orange, "2"),
    (NoteColor::Yellow, "3"),
    (NoteColor::Green, "4"),
    (NoteColor::Teal, "5"),
    (NoteColor::Purple, "6"),
    (NoteColor::Blue, "#3b82f6"),
    (NoteColor::Pink, "#ec4899"),
    (NoteColor::Gray, "#6b7280"),
    (NoteColor::Indigo, "#6366f1"),
    (NoteColor::Brown, "#8b5e34"),
    (NoteColor::White, "#e5e7eb"),
];

/// A file of the format.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Canvas {
    /// Those in front last.
    #[serde(default, deserialize_with = "deserialize_leniently")]
    pub nodes: Vec<Node>,
    #[serde(default, deserialize_with = "deserialize_leniently")]
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Node {
    pub id: String,
    #[serde(flatten)]
    pub content: Content,
    #[serde(serialize_with = "whole")]
    x: f32,
    #[serde(serialize_with = "whole")]
    y: f32,
    #[serde(serialize_with = "whole")]
    width: f32,
    #[serde(serialize_with = "whole")]
    height: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum Content {
    Text {
        text: String,
    },
    /// The path to a file, with `/` between the folders.
    File {
        file: String,
    },
    Link {
        url: String,
    },
    Group {
        #[serde(default)]
        label: Option<String>,
    },
    /// Of a later version of the format.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Edge {
    pub id: String,
    pub from_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_side: Option<String>,
    #[serde(default = "End::none")]
    from_end: End,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to_side: Option<String>,
    #[serde(default = "End::arrow")]
    to_end: End,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

/// What a line has at one of its ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum End {
    None,
    Arrow,
}

impl End {
    fn none() -> Self {
        Self::None
    }

    fn arrow() -> Self {
        Self::Arrow
    }
}

/// The format has whole pixels only.
fn whole<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_i64(value.round() as i64)
}

/// A note as [`Canvas::of`] needs it.
pub(crate) struct NoteFile {
    /// The path to its Markdown file.
    pub path: String,
    pub color: NoteColor,
}

impl Canvas {
    pub fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        let bytes = strip_bom(bytes);
        // What Obsidian makes of a new canvas until something is on it.
        if bytes.trim_ascii().is_empty() {
            return Ok(Self::default());
        }
        // Or a list would do as well, which is taken for the fields in their order.
        let fields: serde_json::Map<String, Value> = serde_json::from_slice(bytes)?;
        serde_json::from_value(fields.into())
    }

    /// `board` with the links between its cards. Only the notes in `files` are on it.
    pub fn of(board: &Board, files: &HashMap<NoteId, NoteFile>, links: &[LinkedPair]) -> Self {
        let frames = board.frames().iter().map(|frame| {
            let label = (!frame.title.is_empty()).then(|| frame.title.clone());
            Node::new(frame.id.to_string(), Content::Group { label }, frame.area)
        });
        let cards = board.cards().iter().filter_map(|card| {
            let note = files.get(&card.note)?;
            let file = note.path.clone();
            Some(Node {
                color: Some(color_code(note.color)),
                ..Node::new(card.note.to_string(), Content::File { file }, card.area)
            })
        });
        let edges = links.iter().filter_map(|link| {
            let [from, to] = [link.from, link.to].map(|note| board.card(note));
            let (from, to) = (from?, to?);
            let (from_side, to_side) = facing_sides(from.area, to.area);
            Some(Edge {
                id: format!("{}-{}", link.from, link.to),
                from_node: link.from.to_string(),
                from_side: Some(side_name(from_side).to_owned()),
                from_end: if link.both_ways {
                    End::Arrow
                } else {
                    End::None
                },
                to_node: link.to.to_string(),
                to_side: Some(side_name(to_side).to_owned()),
                to_end: End::Arrow,
                label: link.label.clone(),
            })
        });
        Self {
            nodes: frames.chain(cards).collect(),
            edges: edges.collect(),
        }
    }
}

impl Node {
    fn new(id: String, content: Content, area: Area) -> Self {
        Self {
            id,
            content,
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            color: None,
        }
    }

    pub fn area(&self) -> Area {
        Area::new(self.x, self.y, self.width, self.height)
    }

    /// The color for a note, if the file says one that makes sense.
    pub fn color(&self) -> Option<NoteColor> {
        let code = self.color.as_deref()?.trim();
        COLORS
            .iter()
            .find(|(_, known)| known.eq_ignore_ascii_case(code))
            .map(|(color, _)| *color)
            .or_else(|| code.parse().ok())
    }
}

impl Edge {
    /// Which nodes this links: from the first to the second one, and back as well if
    /// there are two pairs. A line without arrows is one from its start to its end.
    pub fn directions(&self) -> Vec<(&str, &str)> {
        let (from, to) = (self.from_node.as_str(), self.to_node.as_str());
        match (self.from_end, self.to_end) {
            (End::Arrow, End::None) => vec![(to, from)],
            (End::Arrow, End::Arrow) => vec![(from, to), (to, from)],
            (End::None, _) => vec![(from, to)],
        }
    }

    /// The label as a link can have it, cut off where it gets too long.
    pub fn label(&self) -> Option<String> {
        let label = shortened(self.label.as_deref()?);
        let cut: String = label.chars().take(MAX_LABEL_CHARS).collect();
        let label = cut.trim_end();
        (!label.is_empty()).then(|| label.to_owned())
    }
}

fn color_code(color: NoteColor) -> String {
    let known = COLORS.iter().find(|(known, _)| *known == color);
    known.map_or_else(|| color.to_string(), |(_, code)| (*code).to_owned())
}

fn side_name(side: CardSide) -> &'static str {
    match side {
        CardSide::Top => "top",
        CardSide::Right => "right",
        CardSide::Bottom => "bottom",
        CardSide::Left => "left",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::boards::Card;
    use crate::links::LinkOrigin;

    #[test]
    fn a_board_becomes_a_canvas() {
        let [a, b, gone] = std::array::from_fn(|_| NoteId::new());
        let card = |note, x| Card {
            note,
            area: Area::new(x, 0.4, 200., 100.6),
            ..
        };
        let mut board = Board::new("Plan").expect("a name");
        board
            .add_cards([card(a, 0.), card(b, 400.), card(gone, 800.)])
            .expect("room");
        let frame = board
            .add_frame("Ideas", Area::new(-20., -20., 300., 200.))
            .expect("a frame");
        let file = |path: &str, color| NoteFile {
            path: path.to_owned(),
            color,
        };
        let own = NoteColor::Custom("#7c3aed".parse().expect("a color"));
        let files = HashMap::from([
            (a, file("Plan/A.md", NoteColor::Green)),
            (b, file("Plan/B.md", own)),
        ]);
        let link = |from, to, both_ways, label: Option<&str>| LinkedPair {
            from,
            to,
            both_ways,
            origin: LinkOrigin::Stored,
            label: label.map(str::to_owned),
        };
        let links = [link(b, a, true, Some("next"))];
        let canvas = Canvas::of(&board, &files, &links);
        assert_eq!(
            serde_json::to_value(&canvas).expect("json"),
            json!({
                "nodes": [
                    {
                        "id": frame, "type": "group", "label": "Ideas",
                        "x": -20, "y": -20, "width": 300, "height": 200,
                    },
                    {
                        "id": a, "type": "file", "file": "Plan/A.md", "color": "4",
                        "x": 0, "y": 0, "width": 200, "height": 101,
                    },
                    {
                        "id": b, "type": "file", "file": "Plan/B.md", "color": "#7c3aed",
                        "x": 400, "y": 0, "width": 200, "height": 101,
                    },
                ],
                "edges": [{
                    "id": format!("{b}-{a}"), "label": "next",
                    "fromNode": b, "fromSide": "left", "fromEnd": "arrow",
                    "toNode": a, "toSide": "right", "toEnd": "arrow",
                }],
            })
        );
        let read = Canvas::parse(&serde_json::to_vec(&canvas).expect("json")).expect("a canvas");
        assert_eq!(read.edges, canvas.edges);
        assert_eq!(read.nodes[2].color(), Some(own));
    }

    #[test]
    fn a_canvas_of_another_program_is_read_as_far_as_it_makes_sense() {
        let canvas = json!({
            "nodes": [
                { "id": "1", "type": "text", "text": "# Hi", "x": 0, "y": 0, "width": 250, "height": 60 },
                { "id": "2", "type": "link", "url": "https://example.com", "x": 1.5, "y": 0, "width": 9, "height": 9, "color": "5" },
                { "id": "3", "type": "group", "x": 0, "y": 0, "width": 9, "height": 9, "background": "a.png" },
                { "id": "4", "type": "poll", "x": 0, "y": 0, "width": 9, "height": 9 },
                { "id": "5", "type": "text", "x": 0 },
                { "id": "6", "type": "file", "file": "a.md", "subpath": "#b", "x": 0, "y": 0, "width": 9, "height": 9, "color": "none" },
            ],
            "edges": [
                { "id": "a", "fromNode": "1", "toNode": "2", "label": " a\nb " },
                { "id": "b", "fromNode": "1", "toNode": "2", "fromEnd": "arrow", "toEnd": "none" },
                { "id": "c", "fromNode": "1", "toNode": "2", "toEnd": "none", "label": " " },
                { "id": "d", "fromNode": "1" },
            ],
            "metadata": {},
        });
        let text = format!("\u{feff}{canvas}");
        let canvas = Canvas::parse(text.as_bytes()).expect("a canvas");
        let ids: Vec<_> = canvas.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3", "4", "6"]);
        assert_eq!(canvas.nodes[1].area(), Area::new(1.5, 0., 9., 9.));
        assert_eq!(canvas.nodes[1].color(), Some(NoteColor::Teal));
        assert_eq!(canvas.nodes[2].content, Content::Group { label: None });
        assert_eq!(canvas.nodes[3].content, Content::Unknown);
        assert_eq!(canvas.nodes[4].color(), None);

        let directions: Vec<_> = canvas.edges.iter().map(Edge::directions).collect();
        assert_eq!(directions, [[("1", "2")], [("2", "1")], [("1", "2")]]);
        assert_eq!(canvas.edges[0].label().as_deref(), Some("a b"));
        assert_eq!(canvas.edges[2].label(), None);

        for empty in ["", " \n", "{}"] {
            assert_eq!(
                Canvas::parse(empty.as_bytes()).expect("empty"),
                Canvas::default()
            );
        }
        Canvas::parse(b"[]").unwrap_err();
    }

    #[test]
    fn long_labels_are_cut_off() {
        let edge = json!({
            "id": "a", "fromNode": "1", "toNode": "2", "label": "連".repeat(40),
        });
        let edge: Edge = serde_json::from_value(edge).expect("an edge");
        assert_eq!(edge.label(), Some("連".repeat(MAX_LABEL_CHARS)));
    }

    #[test]
    fn every_ready_made_color_comes_back() {
        for color in NoteColor::PRESETS {
            let node = Node {
                color: Some(color_code(color)),
                ..Node::new(String::new(), Content::Unknown, Area::default())
            };
            assert_eq!(node.color(), Some(color));
        }
    }
}
