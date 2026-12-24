//! The radial tree of the files of a replay.
//!
//! The project root is in the center. Each directory is inside the angle sector
//! of its parent. The width of a sector is in proportion to the count of the
//! files below it.
//!
//! A path comes from a transcript, thus it can have any count of components.
//! For this reason no function here uses recursion.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;

/// The radius of the first ring. The ring of the depth `d` has the radius
/// `RING * sqrt(d)`, thus a few deep files do not make the other rings small.
pub const RING: f64 = 100.0;

/// The part of the circle that belongs to a node, in radians. `start < end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sector {
    /// The angle at which the sector starts.
    pub start: f64,
    /// The angle at which the sector ends.
    pub end: f64,
}

/// A file or a directory.
#[derive(Debug, Clone, PartialEq)]
pub struct Node<'a> {
    /// The last component of the path. `""` for the root.
    pub name: &'a str,
    /// The index of the parent. `None` for the root only. A parent is always
    /// before its children.
    pub parent: Option<usize>,
    /// The part of the circle that the node and the nodes below it use.
    pub sector: Sector,
    /// The horizontal position. The center is at 0.
    pub x: f64,
    /// The vertical position. The center is at 0.
    pub y: f64,
}

/// The nodes of a set of paths, each one with its place.
#[derive(Debug)]
pub struct Tree<'a> {
    nodes: Vec<Node<'a>>,
    children: HashMap<(usize, &'a str), usize>,
}

impl<'a> Tree<'a> {
    /// The index of the root.
    pub const ROOT: usize = 0;

    /// The tree of `paths`, each one with `/` between its components. The order
    /// of the paths and a repeat of a path have no effect.
    #[must_use]
    pub fn new(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let paths: BTreeSet<&'a str> = paths.into_iter().collect();
        let mut tree = Self {
            nodes: vec![Node {
                name: "",
                parent: None,
                sector: Sector {
                    start: 0.0,
                    end: TAU,
                },
                x: 0.0,
                y: 0.0,
            }],
            children: HashMap::new(),
        };
        let ends: Vec<usize> = paths.into_iter().map(|path| tree.add(path)).collect();
        tree.place(&ends);
        tree
    }

    /// Adds each node of `path` that is not in the tree yet. Gives the node of
    /// the path.
    fn add(&mut self, path: &'a str) -> usize {
        components(path).fold(Self::ROOT, |parent, name| {
            let next = self.nodes.len();
            let index = *self.children.entry((parent, name)).or_insert(next);
            if index == next {
                // `place` sets the sector and the position.
                self.nodes.push(Node {
                    name,
                    parent: Some(parent),
                    sector: Sector {
                        start: 0.0,
                        end: 0.0,
                    },
                    x: 0.0,
                    y: 0.0,
                });
            }
            index
        })
    }

    /// Gives each node its sector and its position. `ends` holds the node of
    /// each path.
    fn place(&mut self, ends: &[usize]) {
        // The count of the paths at or below each node.
        let mut weights = vec![0_usize; self.nodes.len()];
        for &end in ends {
            if let Some(weight) = weights.get_mut(end) {
                *weight += 1;
            }
        }
        // The sum of the weights of the children of each node. A child is after
        // its parent, thus its weight is complete when the loop gets to it.
        let mut totals = vec![0_usize; self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate().rev() {
            let (Some(parent), Some(&weight)) = (node.parent, weights.get(index)) else {
                continue;
            };
            if let (Some(above), Some(total)) = (weights.get_mut(parent), totals.get_mut(parent)) {
                *above += weight;
                *total += weight;
            }
        }
        // The sum of the weights of the children that have their sector.
        let mut used = vec![0_usize; self.nodes.len()];
        let mut depths = vec![0_usize; self.nodes.len()];
        for index in 1..self.nodes.len() {
            let Some((above, [node, ..])) = self.nodes.split_at_mut_checked(index) else {
                continue;
            };
            let Some(parent) = node.parent else {
                continue;
            };
            let (Some(outer), Some(&weight), Some(&total), Some(before), Some(&depth)) = (
                above.get(parent),
                weights.get(index),
                totals.get(parent),
                used.get_mut(parent),
                depths.get(parent),
            ) else {
                continue;
            };
            let Sector { start, end } = outer.sector;
            // Each angle comes from the integer sums, thus no error adds up.
            let angle = |sum: usize| start + (end - start) * count(sum) / count(total);
            node.sector = Sector {
                start: angle(*before),
                end: angle(*before + weight),
            };
            *before += weight;
            let middle = f64::midpoint(node.sector.start, node.sector.end);
            let radius = RING * count(depth + 1).sqrt();
            node.x = radius * middle.cos();
            node.y = radius * middle.sin();
            if let Some(own) = depths.get_mut(index) {
                *own = depth + 1;
            }
        }
    }

    /// All nodes. The root is the first one.
    #[must_use]
    pub fn nodes(&self) -> &[Node<'a>] {
        &self.nodes
    }

    /// The index of the node of `path`. `""` is the root. `None` when the tree
    /// does not hold the path.
    #[must_use]
    pub fn node_of(&self, path: &str) -> Option<usize> {
        // The keys can have the shorter life of `path` for this search.
        let children: &HashMap<(usize, &str), usize> = &self.children;
        components(path).try_fold(Self::ROOT, |parent, name| {
            children.get(&(parent, name)).copied()
        })
    }
}

/// The components of `path`, with no empty one.
fn components(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|name| !name.is_empty())
}

/// A count as a float.
fn count(value: usize) -> f64 {
    u32::try_from(value).map_or(f64::INFINITY, f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const TOLERANCE: f64 = 1e-9;

    const SAMPLE: [&str; 7] = [
        "README.md",
        "src/a.rs",
        "src/b.rs",
        "src/deep/c.rs",
        "src/deep/er/d.rs",
        "docs/e.md",
        "(outside)/x",
    ];

    fn close(left: f64, right: f64) -> bool {
        (left - right).abs() <= TOLERANCE
    }

    fn node<'t, 'a>(tree: &'t Tree<'a>, index: usize) -> &'t Node<'a> {
        tree.nodes().get(index).expect("a node")
    }

    fn at<'t, 'a>(tree: &'t Tree<'a>, path: &str) -> &'t Node<'a> {
        node(tree, tree.node_of(path).expect("the path is in the tree"))
    }

    fn width(node: &Node<'_>) -> f64 {
        node.sector.end - node.sector.start
    }

    fn radius(node: &Node<'_>) -> f64 {
        node.x.hypot(node.y)
    }

    /// Paths in several directories of different depth.
    fn many_paths() -> Vec<String> {
        (0..5_000)
            .map(|file| match file % 4 {
                0 => format!("f{file}"),
                1 => format!("a{}/f{file}", file % 7),
                2 => format!("b/c{}/f{file}", file % 11),
                _ => format!("b/c{}/d/e{}/f{file}", file % 3, file % 13),
            })
            .collect()
    }

    /// Checks the rules of the positions and the sectors for each node.
    fn assert_layout(tree: &Tree<'_>) {
        let mut positions = HashSet::new();
        // The end of the last child of each node.
        let mut ends: HashMap<usize, f64> = HashMap::new();
        for (index, child) in tree.nodes().iter().enumerate() {
            assert!(child.sector.start < child.sector.end, "{child:?}");
            assert!(
                positions.insert(format!("{:.6} {:.6}", child.x, child.y)),
                "{child:?}"
            );
            let Some(above) = child.parent else {
                assert_eq!(index, Tree::ROOT);
                continue;
            };
            assert!(above < index);
            let parent = node(tree, above);
            let middle = f64::midpoint(child.sector.start, child.sector.end);
            assert!(middle > parent.sector.start && middle < parent.sector.end);
            assert!(child.sector.start >= parent.sector.start - TOLERANCE);
            assert!(child.sector.end <= parent.sector.end + TOLERANCE);
            // Each sibling starts where the one before it ends.
            let before = ends.insert(above, child.sector.end);
            assert!(close(
                child.sector.start,
                before.unwrap_or(parent.sector.start)
            ));
            assert!(radius(child) > radius(parent));
        }
        for (above, end) in ends {
            assert!(close(end, node(tree, above).sector.end));
        }
    }

    #[test]
    fn the_root_is_at_the_center_and_has_the_full_circle() {
        for tree in [Tree::new([]), Tree::new(SAMPLE)] {
            let root = node(&tree, Tree::ROOT);
            assert_eq!(root.name, "");
            assert_eq!(root.parent, None);
            assert!(close(root.x, 0.0) && close(root.y, 0.0));
            assert!(close(root.sector.start, 0.0) && close(root.sector.end, TAU));
        }
        assert_eq!(Tree::new([]).nodes().len(), 1);
        assert_eq!(Tree::new([""]).nodes().len(), 1);
    }

    #[test]
    fn each_node_is_inside_its_parent_and_siblings_fill_it_with_no_overlap() {
        let tree = Tree::new(SAMPLE);

        assert_eq!(tree.nodes().len(), 13);
        assert_layout(&tree);
    }

    #[test]
    fn a_node_is_in_the_middle_of_its_sector_and_the_outer_rings_are_closer() {
        let tree = Tree::new(["a/b/c/d", "x"]);

        for (path, radius) in [("a", 1.0), ("a/b", 2.0), ("a/b/c", 3.0), ("a/b/c/d", 4.0)] {
            let node = at(&tree, path);
            let middle = f64::midpoint(node.sector.start, node.sector.end);
            let radius = RING * f64::sqrt(radius);
            assert!(close(node.x, radius * middle.cos()), "{path}: {node:?}");
            assert!(close(node.y, radius * middle.sin()), "{path}: {node:?}");
        }
    }

    #[test]
    fn a_set_of_one_path_gives_a_chain_with_the_full_circle() {
        let tree = Tree::new(["src/a.rs"]);

        assert_eq!(tree.nodes().len(), 3);
        let file = at(&tree, "src/a.rs");
        assert_eq!(file.name, "a.rs");
        assert_eq!(file.parent, tree.node_of("src"));
        assert!(close(width(file), TAU));
        assert!(close(radius(file), RING * f64::sqrt(2.0)));
    }

    #[test]
    fn a_set_of_many_paths_obeys_the_layout_rules() {
        let paths = many_paths();

        let tree = Tree::new(paths.iter().map(String::as_str));

        assert!(tree.nodes().len() > 5_000);
        assert!(paths.iter().all(|path| tree.node_of(path).is_some()));
        assert_layout(&tree);
    }

    #[test]
    fn the_order_and_the_repeats_of_the_paths_have_no_effect() {
        let reversed = SAMPLE.iter().rev().chain(&SAMPLE).copied();

        assert_eq!(Tree::new(reversed).nodes(), Tree::new(SAMPLE).nodes());
    }

    #[test]
    fn a_directory_with_three_files_is_three_times_as_wide_as_one_with_one_file() {
        let tree = Tree::new(["big/a", "big/b", "big/c", "small/a"]);

        assert!(close(
            width(at(&tree, "big")),
            3.0 * width(at(&tree, "small"))
        ));
        assert!(close(width(at(&tree, "small")), TAU / 4.0));
    }

    #[test]
    fn a_path_that_is_a_file_and_a_directory_is_one_node() {
        let tree = Tree::new(["src", "src/a", "other"]);

        assert_eq!(tree.nodes().len(), 4);
        // The weight of `src` is 2, but its one child gets all of its sector.
        assert!(close(
            width(at(&tree, "src")),
            2.0 * width(at(&tree, "other"))
        ));
        assert!(close(width(at(&tree, "src/a")), width(at(&tree, "src"))));
    }

    #[test]
    fn node_of_finds_each_file_each_directory_and_the_root() {
        let tree = Tree::new(SAMPLE);

        assert_eq!(tree.node_of(""), Some(Tree::ROOT));
        let mut found = BTreeSet::new();
        for path in SAMPLE.into_iter().chain(["src", "src/deep", "src/deep/er"]) {
            let index = tree.node_of(path).expect("the path is in the tree");
            assert_eq!(
                node(&tree, index).name,
                path.rsplit('/').next().unwrap_or("")
            );
            found.insert(index);
        }
        assert_eq!(found.len(), 10);
    }

    #[test]
    fn node_of_gives_none_for_a_path_that_the_tree_does_not_hold() {
        let tree = Tree::new(["other/x"]);

        for path in ["src/x", "x", "other/y", "other/x/y"] {
            assert_eq!(tree.node_of(path), None, "{path}");
        }
    }

    #[test]
    fn multi_byte_names_stay_as_they_are() {
        let tree = Tree::new(["日本語/café.rs", "日本語/🎉"]);

        assert_eq!(at(&tree, "日本語/café.rs").name, "café.rs");
        assert_eq!(at(&tree, "日本語/🎉").name, "🎉");
        assert_layout(&tree);
    }

    #[test]
    fn a_path_with_very_many_components_does_not_overflow_the_stack() {
        let path = "d/".repeat(100_000);

        let tree = Tree::new([path.as_str()]);

        assert_eq!(tree.nodes().len(), 100_001);
        assert_eq!(tree.node_of(&path), Some(100_000));
    }
}
