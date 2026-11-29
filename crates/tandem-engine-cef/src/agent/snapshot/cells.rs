//! Table and grid cells. A row folds its cells into its name, `SKU-5143 | Keyboard`.
//!
//! In a `grid` or `treegrid`, whose cells are interactive by ARIA, the row keeps its
//! cells as children, in the order of its name, so each has a ref to click or double
//! click. Elsewhere a row keeps only the controls inside its cells.

use super::Item;

/// Cells, which a row folds into its name.
pub(crate) const CELLS: &[&str] = &["cell", "gridcell", "columnheader", "rowheader"];

/// Roles whose rows keep their cells.
const GRIDS: &[&str] = &["grid", "treegrid"];

/// Roles that end a grid, for a table nested in one.
const TABLES: &[&str] = &["table", "grid", "treegrid"];

/// True when every child of a row is a cell, so the row folds them into its name.
pub(crate) fn all_cells(children: &[Item]) -> bool {
    !children.is_empty() && children.iter().all(|c| CELLS.contains(&c.role.as_str()))
}

/// Places the cells of every folded row: kept, and actionable, in a grid, or swapped
/// for the controls inside them anywhere else.
pub(crate) fn place(items: Vec<Item>) -> Vec<Item> {
    place_in(items, false)
}

fn place_in(items: Vec<Item>, in_grid: bool) -> Vec<Item> {
    items
        .into_iter()
        .map(|mut item| {
            let role = item.role.as_str();
            let inside = if TABLES.contains(&role) {
                GRIDS.contains(&role)
            } else {
                in_grid
            };
            if item.cells {
                if inside {
                    for cell in &mut item.children {
                        cell.actionable = true;
                        cell.children = place_in(std::mem::take(&mut cell.children), false);
                    }
                } else {
                    item.cells = false;
                    let controls = std::mem::take(&mut item.children)
                        .into_iter()
                        .flat_map(actionable_within)
                        .collect();
                    item.children = place_in(controls, false);
                }
                return item;
            }
            item.children = place_in(std::mem::take(&mut item.children), inside);
            item
        })
        .collect()
}

/// The actionable items in a cell, the cell itself left out.
fn actionable_within(item: Item) -> Vec<Item> {
    if item.actionable {
        return vec![item];
    }
    item.children
        .into_iter()
        .flat_map(actionable_within)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(role: &str, name: &str, children: Vec<Item>) -> Item {
        Item {
            role: role.into(),
            name: name.into(),
            actionable: role == "button",
            children,
            ..Item::default()
        }
    }

    fn row(cells: Vec<Item>) -> Item {
        Item {
            cells: true,
            ..node("row", "a | b", cells)
        }
    }

    fn cells() -> Vec<Item> {
        vec![
            node("rowheader", "1", vec![]),
            node("gridcell", "b", vec![node("button", "Edit", vec![])]),
        ]
    }

    #[test]
    fn a_grid_row_keeps_its_cells_and_a_table_row_its_controls() {
        let grid = place(vec![node("grid", "Sheet", vec![row(cells())])]);
        let kept = &grid[0].children[0];
        assert!(kept.cells);
        assert_eq!(kept.children.len(), 2);
        assert!(kept.children.iter().all(|c| c.actionable));
        assert_eq!(kept.children[1].children[0].name, "Edit");

        let table = place(vec![node("table", "T", vec![row(cells())])]);
        let kept = &table[0].children[0];
        assert!(!kept.cells);
        assert_eq!(kept.children.len(), 1);
        assert_eq!(kept.children[0].name, "Edit");
    }

    #[test]
    fn a_table_inside_a_grid_cell_is_a_table() {
        let inner = node("table", "Inner", vec![row(cells())]);
        let outer = Item {
            cells: true,
            ..node("row", "x", vec![node("gridcell", "x", vec![inner])])
        };
        let grid = place(vec![node("grid", "G", vec![outer])]);
        let inner_row = &grid[0].children[0].children[0].children[0].children[0];
        assert!(!inner_row.cells);
        assert_eq!(inner_row.children[0].name, "Edit");
    }
}
