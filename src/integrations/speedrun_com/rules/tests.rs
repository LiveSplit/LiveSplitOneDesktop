//! Rule scope, localized summaries and site-specific emote projection.

use crate::{
    integrations::speedrun_com::{rules::*, tests::info},
    localization::SUPPORTED_LANGUAGES,
};
use livesplit_core::{Run, RunEditor, Segment};

#[track_caller]
fn editor() -> RunEditor {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture"));
    RunEditor::new(run).unwrap()
}

fn text(document: &Document) -> String {
    document
        .blocks
        .iter()
        .flat_map(|block| &block.spans)
        .map(|span| match &span.content {
            Content::Text(text) => text.as_str(),
            Content::Image { alt, .. } => alt.as_str(),
        })
        .collect()
}

#[test]
fn every_rule_summary_uses_a_complete_localized_template() {
    let editor = editor();
    let mut info = info();

    for &lang in SUPPORTED_LANGUAGES {
        for (timing, video, label) in [
            (TimingMethod::RealTime, false, None),
            (TimingMethod::RealTime, true, Some(Label::RulesRequireVideo)),
            (
                TimingMethod::RealTimeWithoutLoads,
                false,
                Some(Label::RulesTimedWithoutLoads),
            ),
            (
                TimingMethod::RealTimeWithoutLoads,
                true,
                Some(Label::RulesTimedWithoutLoadsVideo),
            ),
            (
                TimingMethod::GameTime,
                false,
                Some(Label::RulesTimedWithGameTime),
            ),
            (
                TimingMethod::GameTime,
                true,
                Some(Label::RulesTimedWithGameTimeVideo),
            ),
        ] {
            info.game.ruleset.default_time = timing;
            info.game.ruleset.require_video = video;
            let document = document(&info, "Any%", editor.run().metadata(), lang);
            let summaries: Vec<_> = document
                .blocks
                .iter()
                .filter(|block| block.spans.first().is_some_and(|span| span.format.italic))
                .collect();

            if let Some(label) = label {
                assert_eq!(summaries.len(), 1);

                assert_eq!(
                    text(&Document {
                        blocks: vec![(*summaries[0]).clone()],
                    }),
                    resolve(label, lang)
                );
            } else {
                assert!(summaries.is_empty());
            }
        }
    }
}

#[test]
fn summaries_and_selected_subcategory_rules_follow_the_web_projection() {
    let mut info = info();
    info.game.ruleset.default_time = TimingMethod::GameTime;
    info.game.ruleset.require_video = true;
    let mut value = info.game.variables.data[1]
        .values
        .values
        .get("first")
        .unwrap()
        .clone();
    value.rules = Some("**Selected** rules".into());
    info.game.variables.data[1]
        .values
        .values
        .insert("first", value);
    let mut editor = editor();
    editor.set_speedrun_com_variable("Category Variable", "First");

    for &lang in SUPPORTED_LANGUAGES {
        let rules = document(&info, "Any%", editor.run().metadata(), lang);
        let contents = text(&rules);
        assert!(contents.contains(resolve(Label::RulesTimedWithGameTimeVideo, lang)));
        assert!(contents.contains("Category rules") && contents.contains("Selected rules"));

        assert!(
            !text(&document(&info, "100%", editor.run().metadata(), lang))
                .contains("Selected rules")
        );
    }
}

#[test]
fn category_rules_preserve_authored_headings_without_an_extra_category_title() {
    let mut info = info();
    info.categories[0].rules = Some("# Authored title\n\nCategory rules".into());
    let editor = editor();
    let document = document(&info, "Any%", editor.run().metadata(), Lang::English);
    let headings: Vec<_> = document
        .blocks
        .iter()
        .filter(|block| matches!(block.kind, Kind::Heading(_)))
        .collect();
    assert_eq!(headings.len(), 1);

    assert_eq!(
        text(&Document {
            blocks: vec![headings[0].clone()]
        }),
        "Authored title"
    );
}

#[test]
fn emotes_expand_as_inline_images_while_code_and_links_stay_literal() {
    let mut document = Document::parse(
        "Kappa 日本語 :) `Kappa` [Kappa](https://example.org/Kappa)\n\n![flag](/images/flags/de.png)",
    );
    emotes::expand(&mut document);
    document.resolve_urls("https://www.speedrun.com/");
    let spans = document
        .blocks
        .iter()
        .flat_map(|block| &block.spans)
        .collect::<Vec<_>>();

    assert_eq!(
        spans
            .iter()
            .filter(|span| matches!(&span.content, Content::Image { inline: true, .. }))
            .count(),
        2
    );

    assert!(
        spans.iter().any(|span| span.format.code
            && matches!(&span.content, Content::Text(text) if text == "Kappa"))
    );

    assert!(
        document
            .images()
            .any(|url| url == "https://www.speedrun.com/images/flags/de.png")
    );
}
