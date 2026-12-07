//! Who is on-call, and who will be.

use super::fetch::{self, Fetched};
use super::{today, ui};
use crate::model::{self, Rotation, Shift, short_day};
use leptos::prelude::*;

/// The rotation as a calendar, which is kept beside it.
const CALENDAR: &str = "../oncall/rotation.ics";

/// Someone, by their login, linked to them on GitHub.
fn person(login: &str) -> impl IntoView + use<> {
    ui::github_link("person", format!("https://github.com/{login}"), "On GitHub", login.to_string())
}

/// Whose days a shift is of, if they are someone else's, and why, if that is said.
fn why(shift: &Shift) -> String {
    match (&shift.covering, &shift.reason) {
        (Some(covering), Some(reason)) => format!("for {covering}: {reason}"),
        (Some(covering), None) => format!("for {covering}"),
        (None, Some(reason)) => reason.clone(),
        (None, None) => String::new(),
    }
}

/// Who is on-call now, until when, and who is after them.
fn headline(now: Option<&Shift>, next: Option<&Shift>) -> impl IntoView + use<> {
    let Some(now) = now else {
        return view! { <p class="headline">"Nobody is on-call today."</p> }.into_any();
    };
    let covering = now.covering.clone().map(|covering| view! { ", for " {person(&covering)} });
    let then = next.map(|next| view! { " Then " {person(&next.oncall)} "." });
    view! {
        <p class="headline">
            <span class="badge rate-100">{person(&now.oncall)}</span>
            " is on-call until " {short_day(&now.until())} {covering} "." {then}
        </p>
    }
    .into_any()
}

/// The shifts from today, for as long as it takes everyone to have had one.
fn shifts(rotation: &Rotation, shown: RwSignal<usize>) -> AnyView {
    let today = today()[..10].to_string();
    let weeks = u32::try_from(rotation.rotation.len()).unwrap_or(u32::MAX).saturating_add(1);
    let shifts = rotation.shifts(&today, weeks);
    let (now, next) = model::now_and_next(&shifts, &today);
    let count = shifts.len();
    let rows = shifts
        .iter()
        .take(shown.get())
        .map(|shift| {
            let class = if Some(shift) == now { "now" } else { "" };
            view! {
                <tr class=class>
                    <td>{short_day(&shift.start)}</td>
                    <td>{short_day(&shift.last)}</td>
                    <th>{person(&shift.oncall)}</th>
                    <td class="muted">{why(shift)}</td>
                </tr>
            }
        })
        .collect_view();
    view! {
        {headline(now, next)}
        {(count > 0).then(|| view! {
            <h2>"Shifts"</h2>
            <table class="list shifts">
                <thead><tr><th>"From"</th><th>"To"</th><th>"On-call"</th><th></th></tr></thead>
                <tbody>{rows}</tbody>
            </table>
            {ui::more(shown, count)}
        })}
    }
    .into_any()
}

pub fn oncall_page() -> AnyView {
    let shown = RwSignal::new(ui::PAGE);
    let body = move || {
        let fetched = fetch::rotation();
        let Some(rotation) = fetched.loaded() else {
            let said = match fetched {
                Fetched::Loading => return ui::fetching("the rotation".into()),
                Fetched::Missing => "There is no rotation.",
                Fetched::Unreadable => "The rotation could not be read.",
                _ => "The rotation could not be fetched. Going to it again tries again.",
            };
            return view! { <p class="note nothing">{said}</p> }.into_any();
        };
        let problems = rotation
            .problems()
            .into_iter()
            .map(|problem| view! { <p class="note problem">{problem}</p> })
            .collect_view();
        let source = rotation.source.clone().map(|source| view! { " It is changed " <a href=source>"where it is kept"</a> "." });
        view! {
            {problems}
            {shifts(rotation, shown)}
            <p class="note">
                "The days are in UTC. The rotation can be subscribed to as "
                <a href=CALENDAR>"a calendar"</a> "." {source}
            </p>
        }
        .into_any()
    };
    view! {
        <h1>"On-call"</h1>
        {body}
    }
    .into_any()
}
