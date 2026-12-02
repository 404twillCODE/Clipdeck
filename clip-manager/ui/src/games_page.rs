//! Every game that has clips, with how many. Choosing one shows its clips in the Library.
use super::*;
use crate::state::State;

#[component]
pub fn GamesPage(state: State) -> impl IntoView {
    let games = RwSignal::new(Vec::<(String, usize)>::new());
    let loaded = RwSignal::new(false);
    let ticket = StoredValue::new(0u32);
    Effect::new(move |_| {
        state.revision.track();
        if state.screen.get() != "Games" {
            return;
        }
        let mine = ticket.get_value() + 1;
        ticket.set_value(mine);
        spawn_local(async move {
            let Ok(all) = crate::home::clips("All").await else {
                return;
            };
            if ticket.get_value() != mine {
                return;
            }
            let mut found: Vec<(String, usize)> = Vec::new();
            for entry in all.iter().filter(|e| !e.game.is_empty()) {
                match found.iter_mut().find(|(name, _)| *name == entry.game) {
                    Some((_, count)) => *count += 1,
                    None => found.push((entry.game.clone(), 1)),
                }
            }
            found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            games.set(found);
            loaded.set(true);
        });
    });
    view! {
        <div class="page">
            <div class="page-title">
                <h2>"Games"</h2>
                <p class="muted">"Choose a game to see its clips."</p>
            </div>
            <Show when=move || loaded.get() && games.with(Vec::is_empty)>
                <p class="muted">
                    "No games yet. Clips get a game name when Clipdeck sees a game running as you save them."
                </p>
            </Show>
            <div class="game-grid" data-test="game-grid">
                {move || {
                    games
                        .get()
                        .into_iter()
                        .map(|(name, count)| {
                            let wanted = name.clone();
                            let test = format!("games-{name}");
                            view! {
                                <button
                                    class="game-tile"
                                    data-test=test
                                    on:click=move |_| {
                                        state.wanted_game.set(wanted.clone());
                                        state.screen.set("Library")
                                    }
                                >
                                    <strong>{name}</strong>
                                    <span class="muted">
                                        {if count == 1 { "1 clip".to_owned() } else { format!("{count} clips") }}
                                    </span>
                                </button>
                            }
                        })
                        .collect_view()
                }}
            </div>
        </div>
    }
}
