//! A branch over the 7 or 30 days to a day, which may be of more than one month: how it went, as
//! its "last week" and "last month" badges count it, on each of the days, and its commits and
//! their runs, as a month shows them.

use super::fetch::{self, has_report};
use super::render;
use super::runs::runs_table;
use super::today;
use super::ui;
use crate::model::{self, Span, period_name};
use crate::route::{Route, Window, runs_href};
use crate::view::Node;
use leptos::prelude::*;

pub fn days_page(window: Window, end: String, branch: String) -> AnyView {
    let days = model::days_to(&end, window.days());
    let months = model::months_in(&days);
    (move || {
        let title = format!("{} days to {}", window.days(), period_name(&end[..7], Some(&end)));
        let Some(reports) = fetch::reports(&months) else {
            return ui::fetching(format!("the reports of {}", months.join(", ")));
        };
        let mut page = vec![steps(title, window, &end, &branch)];
        if !reports.problems.is_empty() {
            page.push(ui::problems_note("reports", &reports.problems));
        }
        let Some(links) = reports.found().last().map(|(_, report)| report.links()) else {
            ui::no_headline();
            page.push(Node::note("There are no reports of these days."));
            return render::view(page);
        };
        let span = Span::of(&days, &branch, |month| reports.get(month));
        if span.tally.with_ci > 0 {
            page.push(ui::headline(span.tally, false));
        } else {
            ui::no_headline();
        }
        // Each day links to its commits and their runs.
        page.push(ui::days_strip(&days, None, &|date, _| runs_href(&date[..7], Some(date), &branch), &|date| span.on(date)));
        view! {
            {render::view(page)}
            {runs_table(&links, &span.history, &span.failures, &months, None, &branch)}
        }
        .into_any()
    })
    .into_any()
}

/// The days before and after, as many again. A step is left out if there are no reports of
/// any of its days. Days up to today are linked to as such, so that they stay up to today.
fn steps(title: String, window: Window, end: &str, branch: &str) -> Node {
    let today = today()[..10].to_string();
    let (before, after) = model::steps_to(end, window.days(), &today);
    let step = |to: String| {
        let reported = model::months_in(&model::days_to(&to, window.days())).iter().any(|month| has_report(month));
        let href = if to == today { window.today_href(branch) } else { Route::Days { window, end: to.clone(), branch: branch.to_string() }.href() };
        reported.then(|| (href, window.to(&to)))
    };
    Node::Steps { title, before: step(before), after: after.and_then(step) }
}
