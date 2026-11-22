//! Balanced list/quote/table containers around selected block fragments.
//! Selection may start inside any nesting level. Synthetic outer containers
//! make such fragments independently pasteable without copying unselected text.

use crate::text::markdown::{Block, Kind};
use std::fmt::Write;

#[derive(Default)]
pub(crate) struct Containers {
    lists: Vec<bool>,
    quote_depth: usize,
    table_row: Option<usize>,
}

impl Containers {
    fn close_table(&mut self, html: &mut String) {
        if self.table_row.take().is_some() {
            html.push_str("</tr></table>");
        }
    }

    fn close_lists(&mut self, html: &mut String, depth: usize) {
        while self.lists.len() > depth {
            let ordered = self
                .lists
                .pop()
                .expect("the loop checked a nonempty list stack");
            html.push_str(if ordered { "</li></ol>" } else { "</li></ul>" });
        }
    }

    pub fn before(&mut self, html: &mut String, block: &Block, previous: Option<&Block>) {
        let context_changed = previous.is_some_and(|previous| {
            previous.quote_depth != block.quote_depth || previous.indent != block.indent
        });

        let new_table = matches!(
            block.kind,
            Kind::TableCell {
                row: 0,
                column: 0,
                ..
            }
        );

        if context_changed || new_table || !matches!(block.kind, Kind::TableCell { .. }) {
            self.close_table(html);
        }

        if block.quote_depth != self.quote_depth {
            // The model stores nesting depths rather than a source AST. Keep a
            // consistent quote-outside-list order, closing inner lists before
            // changing quote depth so the copied HTML always remains balanced.
            self.close_lists(html, 0);

            while self.quote_depth > block.quote_depth {
                html.push_str("</blockquote>");
                self.quote_depth -= 1;
            }

            while self.quote_depth < block.quote_depth {
                html.push_str("<blockquote>");
                self.quote_depth += 1;
            }
        } else {
            self.close_lists(html, block.indent);
        }

        let ordered = block.marker.as_ref().is_some_and(|marker| marker != "•");

        if block.marker.is_some()
            && self.lists.len() == block.indent
            && self
                .lists
                .last()
                .is_some_and(|previous| *previous != ordered)
        {
            self.close_lists(html, block.indent.saturating_sub(1));
        }

        let mut opened = false;

        while self.lists.len() < block.indent {
            if ordered {
                let number = block
                    .marker
                    .as_deref()
                    .unwrap_or("1.")
                    .trim_end_matches('.')
                    .parse::<u64>()
                    .unwrap_or(1);
                write!(html, "<ol start=\"{number}\"><li>")
                    .expect("writing into a String cannot fail");
            } else {
                html.push_str("<ul><li>");
            }

            self.lists.push(ordered);
            opened = true;
        }

        if block.indent > 0 && block.marker.is_some() && !opened {
            html.push_str("</li><li>");
        }

        if let Kind::TableCell { row, .. } = block.kind
            && self.table_row != Some(row)
        {
            html.push_str(if self.table_row.is_some() {
                "</tr><tr>"
            } else {
                "<table><tr>"
            });
            self.table_row = Some(row);
        }
    }

    pub fn finish(&mut self, html: &mut String) {
        self.close_table(html);
        self.close_lists(html, 0);

        while self.quote_depth > 0 {
            html.push_str("</blockquote>");
            self.quote_depth -= 1;
        }
    }
}
