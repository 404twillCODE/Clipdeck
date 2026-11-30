//! Getting a clip out: paste it into a chat, or keep a copy here.
use super::*;
use crate::icons::Icon;

#[component]
pub fn Share(
    name: Signal<String>,
    remote: ReadSignal<bool>,
    copy: Callback<()>,
    save: Callback<()>,
    close: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="dialog-shade" on:click=move |_| close.run(())>
            <div class="dialog" role="dialog" aria-label="Share this clip" on:click=|e| e.stop_propagation()>
                <div class="dialog-head">
                    <h2>"Share this clip"</h2>
                    <button class="icon-button" aria-label="Close" on:click=move |_| close.run(())>
                        <Icon name="close" />
                    </button>
                </div>
                <p class="muted">{name}</p>
                <button class="primary big" data-test="share-copy" on:click=move |_| copy.run(())>
                    <Icon name="copy" />
                    "Copy video file"
                </button>
                <p class="muted">"Then paste it straight into Discord."</p>
                <button class="big" data-test="share-save" on:click=move |_| save.run(())>
                    <Icon name="down" />
                    {move || if remote.get() { "Download to this computer" } else { "Show the file" }}
                </button>
            </div>
        </div>
    }
}
