//! A month, or a day of it: of a branch, as a summary or its commits and runs, or of all the
//! branches.

use super::failures::{Filter, failure_table, most_failed_jobs};
use super::fetch::{self, Fetched};
use super::flash;
use super::runs::runs_table;
use super::plugin;
use super::render;
use super::ui::{self, Link};
use crate::model::{self, Counts, Report, Tally, month_name, period_name, rate_text};
use crate::route::{month_href, runs_href};
use crate::view::{Cell, Grid, GridCell, GridRow, Head, Node, Rate, Shade, Table, Tone};
use leptos::prelude::*;
use std::collections::BTreeMap;

pub fn month_page(month: String, day: Option<String>, branch: String, runs: bool) -> AnyView {
    let link = ui::link_of(runs);
    (move || match fetch::report(&month) {
        Fetched::Loading => ui::fetching(format!("the report of {month}")),
        Fetched::Loaded(report) => branch_page(&report, &month, day.as_deref(), &branch, runs),
        fetched => {
            ui::no_headline();
            view! {
            {ui::month_steps(period_name(&month, day.as_deref()), &month, day.as_deref(), &branch, link)}
            {ui::not_had(&fetched, &month)}
            }
            .into_any()
        }
    })
    .into_any()
}

/// That CI did not run, on the day or in the month, which is all there is to show.
fn nothing(on: &str, day: Option<&str>) -> impl IntoView + use<> {
    let when = if day.is_some() { "on this day" } else { "in this month" };
    view! { <p class="note nothing">{format!("CI did not run on {on} {when}.")}</p> }
}

fn branch_page(report: &Report, month: &str, day: Option<&str>, branch: &str, runs: bool) -> AnyView {
    let link = ui::link_of(runs);
    let links = report.links();
    let tabs = report
        .branch_names()
        .into_iter()
        .map(|name| ui::branch_tab(&name, Some(report.tally(Some(&name), day)), link(month, day, &name), name == branch));
    let title = match day {
        Some(_) => period_name(month, day),
        None => format!("{}{}", period_name(month, None), if report.complete { "" } else { ", so far" }),
    };
    // Which view of the branch it is, as there are two.
    let title = match (branch.is_empty(), runs) {
        (true, _) => title,
        (false, false) => format!("{title} (Summary)"),
        (false, true) => format!("{title} (Commits and runs)"),
    };
    let (summary_class, runs_class) = if runs { ("", "current") } else { ("current", "") };
    let header = view! {
        {ui::month_steps(title, month, day, branch, link)}
        {render::one(ui::tab_bar(link(month, day, ""), branch.is_empty(), tabs))}
        {(!branch.is_empty()).then(|| view! {
            <nav class="views">
                <a class=summary_class href=month_href(month, day, branch)>"Summary"</a>
                <a class=runs_class href=runs_href(month, day, branch)>"Commits and runs"</a>
            </nav>
        })}
    };
    if branch.is_empty() {
        return view! { {header} {all_branches(report, month, day, link)} }.into_any();
    }
    let Some(data) = report.branches.get(branch) else {
        ui::no_headline();
        return view! { {header} {nothing(branch, None)} }.into_any();
    };
    let tally = report.tally(Some(branch), day);
    let tally_of = |date: &str| data.days.get(date).map(Tally::of_day).unwrap_or_default();
    let days = render::one(ui::day_strip(month, day, branch, link, &tally_of));
    // The commits are listed whether CI ran on them or not.
    if runs {
        return view! {
            {header}
            {if tally.with_ci > 0 { Some(render::one(ui::headline(tally, false))) } else { ui::no_headline(); None }}
            {days}
            {runs_table(&links, &data.history, &data.failures, &[month.to_string()], day, branch)}
        }
        .into_any();
    }
    // A day or month CI did not run on has nothing else to summarise, but the tests of reruns
    // of earlier commits which failed on it.
    if tally.with_ci == 0 {
        ui::no_headline();
        return view! { {header} {days} {nothing(branch, day)} {plugin::period(month, day, branch)} }.into_any();
    }

    let workflows = data.workflows_on(day);
    let failures = model::failures_on(&data.failures, day);
    let allowed = model::failures_on(&data.allowed_failures, day);
    let failed = !failures.is_empty() || !allowed.is_empty();
    // Which of the failed runs are listed, which choosing a workflow or a job sets.
    let filter = Filter::from_url();
    filter.takes_picks();
    let by_day = day.is_none().then(|| render::view(ui::by_day(month, branch, link, &tally_of)));

    view! {
        {header}
        {render::one(ui::headline(tally, false))}
        {days}
        {by_day}
        <div class="columns">
            {workflows_table(&workflows, filter)}
            {if failed { most_failed_jobs(&failures, filter).into_any() } else { no_failures().into_any() }}
        </div>
        // The tests which failed, which is by when their runs were, and may be when no commit
        // failed, as a rerun of an earlier one may be.
        {plugin::period(month, day, branch)}
        // The runs which failed, when any did.
        {failed.then(|| view! {
            <section id="failed-runs">
                <h2 class="failed">"Failed runs"</h2>
                {failure_table(&links, &failures, &allowed, filter)}
            </section>
        })}
    }
    .into_any()
}

/// In the place of the jobs which failed, when none did.
fn no_failures() -> impl IntoView + use<> {
    view! {
        <section class="no-failures">
            <span class="tick" aria-hidden="true">"✓"</span>
            <p>"No failures"</p>
        </section>
    }
}

/// The workflows, with those that failed most first. Picking one that failed lists its
/// failed runs.
fn workflows_table(workflows: &BTreeMap<String, Counts>, filter: Filter) -> impl IntoView + use<> {
    let rows = model::workflow_rows(workflows);
    render::live(move || {
        // Each column is shaded by the most in it.
        let most = |count: fn(&Counts) -> u32| f64::from(rows.iter().map(|(_, c)| count(c)).max().unwrap_or_default());
        let count = |count: u32, shade, most| Cell::Count { text: count.to_string(), shade: Some(shade), value: f64::from(count), most };
        let (passed, failed, cancelled) = (most(|c| c.success), most(|c| c.failure), most(|c| c.cancelled));
        let chosen = filter.workflow.get();
        let head = |text: &str, name: &str, title: Option<&str>| Head { text: text.into(), number: !text.is_empty(), name: name.into(), title: title.map(str::to_string) };
        let table = Table {
            head: vec![
                head("", "", None),
                head("Passed", "", None),
                head("✓", "passed", Some("Runs of the workflow which passed")),
                head("✗", "failed", Some("Runs of the workflow which failed")),
                head("⊘", "cancelled", Some("Runs of the workflow which were cancelled")),
            ],
            rows: rows
                .iter()
                .map(|(name, counts)| {
                    vec![
                        Cell::Name(name.clone()),
                        Cell::Rate { text: rate_text(counts.pass_rate), rate: Rate::of(counts.pass_rate) },
                        count(counts.success, Shade::Passed, passed),
                        count(counts.failure, Shade::Failed, failed),
                        count(counts.cancelled, Shade::Cancelled, cancelled),
                    ]
                })
                .collect(),
            name: "workflows".into(),
            // Only failed runs are listed, and not those which were cancelled.
            picks: rows.iter().map(|(name, counts)| (counts.failure > 0).then(|| Filter::pick(name, None))).collect(),
            picked: rows.iter().position(|(name, counts)| counts.failure > 0 && chosen.as_ref() == Some(name)),
            pick_title: Some("List the runs of this workflow which failed".into()),
            faded: rows.iter().enumerate().filter(|(_, (_, counts))| counts.failure + counts.cancelled == 0).map(|(at, _)| at).collect(),
            ..Table::default()
        };
        vec![Node::Section { name: String::new(), of: vec![Node::Heading { text: "Workflows".into(), tone: Tone::Plain }, Node::Table(table)] }]
    })
}

/// All the branches in a month, or on a day of it: how each went on each day, and the tests
/// which failed most on any of them.
fn all_branches(report: &Report, month: &str, day: Option<&str>, link: Link) -> AnyView {
    let tally_of = |date: &str| report.tally(None, Some(date));
    let tally = report.tally(None, day);
    let names = report.branch_names();
    if tally.with_ci == 0 {
        ui::no_headline();
        // The branches are noted even when CI did not run, so a new one flashes when it does.
        flash::rows(&flash::on_page("branches"), names.iter().map(|name| (name.as_str(), 0)));
        let days = render::one(ui::day_strip(month, day, "", link, &tally_of));
        return view! { {days} {nothing("any branch", day)} {plugin::period(month, day, "")} }.into_any();
    }
    let dates = model::days_of(month);
    let cell = |name: &str, date: &str| {
        let on = Some(report.tally(Some(name), Some(date))).filter(|t| t.with_ci > 0);
        // A dot has no text, so its title says how many commits there were.
        let title = Tally::describe(on, &format!("{name}, {date}"));
        GridCell { text: String::new(), title, href: on.map(|_| link(month, Some(date), name)), rate: Rate::of(on.and_then(|t| t.rate())) }
    };
    let grid = Grid {
        head: dates.iter().map(|date| (date[8..].to_string(), None)).collect(),
        total: day.map_or_else(|| month_name(month).to_string(), |d| d[8..].to_string()),
        rows: names
            .iter()
            .map(|name| {
                let total = report.tally(Some(name), day);
                GridRow {
                    name: name.clone(),
                    href: Some(link(month, day, name)),
                    cells: dates.iter().map(|date| cell(name, date)).collect(),
                    total: GridCell { text: rate_text(total.rate()), title: total.title(), href: None, rate: Rate::of(total.rate()) },
                }
            })
            .collect(),
        current: day.and_then(|day| dates.iter().position(|date| date == day)),
        dots: true,
        flash: Some("branches".into()),
    };
    let mut page = vec![ui::headline(tally, true), ui::day_strip(month, day, "", link, &tally_of)];
    if day.is_none() {
        page.extend(ui::by_day(month, "", link, &tally_of));
    }
    page.push(Node::note("How each branch went on each day. A branch links to it in the month, and a day to the branch on it."));
    page.push(Node::Grid(grid));
    view! { {render::view(page)} {plugin::period(month, day, "")} }.into_any()
}
