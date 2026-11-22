//! Projection of game/category/subcategory rules into generic Markdown content.
//! Site-specific emotes and URL bases live here, never in GUI parsing or drawing.
//! Only applicable, selected subcategory values contribute their extra rules.

mod emotes;
#[cfg(test)]
mod tests;

use crate::{
    integrations::speedrun_com::GameInfo,
    localization::{Label, resolve},
};
use livesplit_core::{Lang, networking::speedrun_com::TimingMethod, run::RunMetadata};
use livesplit_gui::markdown::{Block, Content, Document, Format, Kind, Span};

fn plain(text: String, kind: Kind) -> Block {
    Block {
        kind,
        spans: vec![Span {
            content: Content::Text(text),
            format: Format::default(),
        }],
        ..Block::default()
    }
}

pub fn document(info: &GameInfo, category: &str, metadata: &RunMetadata, lang: Lang) -> Document {
    let mut document = Document::default();
    let rules = &info.game.ruleset;

    // These are complete localized templates rather than noun/verb fragments.
    // Languages need different clause endings and orders for combined rules.
    let summary = match (rules.default_time, rules.require_video) {
        (TimingMethod::RealTime, false) => None,
        (TimingMethod::RealTime, true) => Some(Label::RulesRequireVideo),
        (TimingMethod::RealTimeWithoutLoads, false) => Some(Label::RulesTimedWithoutLoads),
        (TimingMethod::RealTimeWithoutLoads, true) => Some(Label::RulesTimedWithoutLoadsVideo),
        (TimingMethod::GameTime, false) => Some(Label::RulesTimedWithGameTime),
        (TimingMethod::GameTime, true) => Some(Label::RulesTimedWithGameTimeVideo),
    };

    if let Some(summary) = summary {
        let mut block = plain(resolve(summary, lang).to_owned(), Kind::Paragraph);

        block.spans[0].format.italic = true;
        document.blocks.push(block);
    }

    let category = info.category(category);

    if let Some(category) = category
        && let Some(rules) = &category.rules
        && !rules.trim().is_empty()
    {
        // The selected category is already named by the editor. Preserve only
        // authored headings here, matching the web rules view.
        document.blocks.extend(Document::parse(rules).blocks);
    }

    for variable in &info.game.variables.data {
        if !variable.is_subcategory || !variable.applies_to(category) {
            continue;
        }

        let selected = metadata.speedrun_com_variables.get(&variable.name);

        if let Some((_, value)) = variable
            .values
            .values
            .iter()
            .find(|(_, value)| selected == Some(&value.label))
            && let Some(rules) = &value.rules
            && !rules.trim().is_empty()
        {
            document.blocks.push(plain(
                format!("{} {}", value.label, resolve(Label::Rules, lang)),
                Kind::Heading(2),
            ));
            document.blocks.extend(Document::parse(rules).blocks);
        }
    }

    // Resolve synthetic emote images together with authored URLs, so both use
    // the same web-only origin policy. Downloading and decoding stay separate.
    emotes::expand(&mut document);
    document.resolve_urls("https://www.speedrun.com/");
    document
}
