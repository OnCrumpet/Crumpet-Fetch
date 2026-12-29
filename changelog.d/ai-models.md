- AI models that run on the person's own device, from Hugging Face
  (`SourceKind::HuggingFace`, ids `hf:owner/model`): search, browse, pages and pasted links.
  Only GGUF files are offered, which hold no program. Each is checked against the device's
  memory and its graphics card's (`Platform::memory`, `memory::verdict`), and one that would
  not run is hidden with what it needs. A licence with terms of its own is named to be agreed to.
- Installing a model puts it into Jan on a computer (`Action::AiModel`, `ai_models`), checked
  against its published SHA-256, and removing it takes it out again. A model the person got in
  Jan themselves is never touched. On Android, PocketPal AI is opened on the model.
- A model's file that is newer than the app that runs it is hidden with that as its reason
  (`Format::NewerAiModel`): its engine may not know it yet.
- `memory::fit` says what a model takes of the device's memory and whether it is quick there.
- `Platform::jan` says whether Jan is here and when it was made (`jan`); `Catalog::browse_or_why`
  says why a source's list could not be had.
