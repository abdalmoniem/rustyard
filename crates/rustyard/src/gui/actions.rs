use super::*;

type Takeovers = Vec<(String, Vec<String>, NameMode)>;

impl Rustyard {
    pub(super) fn run_plans(
        &mut self,
        plans: Vec<Plan>,
        update: bool,
        add_path: bool,
        takeovers: Takeovers,
        watch: bool,
    ) -> Task<Message> {
        let label = if update { "Updating…" } else { "Installing…" };
        let (running, plans): (Vec<Plan>, Vec<Plan>) = plans.into_iter().partition(|p| self.busy.contains_key(&p.id));
        if !running.is_empty() {
            let names: Vec<&str> = running.iter().map(|p| p.name.as_str()).collect();
            self.notify(format!("Already in progress: {}.", names.join(", ")), false);
        }
        let jobs: Vec<(Plan, App, Option<takeover::Names>)> = plans
            .into_iter()
            .filter_map(|p| {
                let app = self.index.app(&p.id).cloned()?;
                let names = takeovers
                    .iter()
                    .find(|(id, ..)| *id == p.id)
                    .filter(|_| p.is_automatic())
                    .map(|(_, names, mode)| (names.clone(), *mode));
                Some((p, app, names))
            })
            .collect();
        if jobs.is_empty() {
            return self.show_next();
        }
        for (p, ..) in &jobs {
            self.busy
                .insert(p.id.clone(), if p.adopts() { "Adding…" } else { label });
            self.progress.remove(&p.id);
        }
        self.runs += 1;
        let run = self.runs;
        if watch {
            let apps: Vec<(String, String)> = jobs.iter().map(|(p, ..)| (p.id.clone(), p.name.clone())).collect();
            let replacing = jobs.iter().all(|(.., t)| t.is_some());
            self.run = Some(Run::new(run, update, replacing, &apps));
        }
        let (host, paths) = (self.host.clone(), self.paths.clone());
        let (tx, rx) = iced::futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let step = |i: usize, s: Step| drop(tx.unbounded_send(Message::Step(run, i, s)));
            let mut results = Vec::new();
            let mut notes: Vec<String> = Vec::new();
            let report = |i: usize| {
                let mut last = None;
                let mut card = throttled(&jobs[i].0.id, |m| drop(tx.unbounded_send(m)));
                move |p: Progress| {
                    card(p.clone());
                    if let Some(s) = Step::from_progress(p, &mut last) {
                        step(i, s);
                    }
                }
            };
            let plans: Vec<&Plan> = jobs.iter().map(|(p, ..)| p).collect();
            install::fetch_ahead(&plans, &paths, report, |i, download| {
                let (plan, app, takeover) = &jobs[i];
                let r = download.and_then(|d| {
                    install::complete(plan, app, &host, &paths, d, install::Console::Watched, &mut report(i))
                });
                let (mut r, note) = match r {
                    Ok(done) => (Ok(done.receipt), done.note),
                    Err(e) => (Err(e), None),
                };
                let mut said = vec![note];
                if let (Ok(receipt), Some((names, mode))) = (&mut r, takeover) {
                    step(i, Step::Rename);
                    said.push(take_over(
                        &paths,
                        app.id(),
                        replace::apply(&paths, app, names, *mode),
                        receipt,
                    ));
                }
                for n in said.into_iter().flatten() {
                    if !notes.iter().any(|said| said.ends_with(n.as_str())) {
                        notes.push(n);
                    }
                }
                step(
                    i,
                    match &r {
                        Ok(receipt) => Step::Done(after(receipt, app)),
                        Err(e) => Step::Failed(e.to_string()),
                    },
                );
                results.push((plan.id.clone(), r.map_err(|e| e.to_string())));
            });
            let wants_path = add_path
                && results
                    .iter()
                    .any(|(_, r)| r.as_ref().is_ok_and(|r| !r.executables.is_empty()));
            if let Some(Err(e)) = wants_path.then(|| pathenv::add_bin_to_path(&paths)) {
                notes.insert(0, format!("Could not add Rustyard to your PATH: {e}"));
            }
            let _ = tx.unbounded_send(Message::Done {
                run,
                update,
                installs: results,
                notes,
            });
        });
        Task::run(rx, |m| m)
    }

    pub(super) fn no_questions(
        &self,
        plans: &[Plan],
        rows: &[takeover::Row],
        replace: bool,
        blocked: Option<&str>,
    ) -> Option<(bool, Takeovers)> {
        let now = rustyard_core::policy::now_secs();
        let plain = |p: &Plan| {
            !p.elevated
                && (install::unattended(p) || matches!(p.action, Action::Package { .. }))
                && self
                    .index
                    .app(&p.id)
                    .is_none_or(|a| a.new_project_warning(p.sha256(), now).is_empty())
        };
        if !plans.iter().all(plain) || (replace && blocked.is_some()) {
            return None;
        }
        let mut takeovers = Vec::new();
        if replace {
            let choices = Choices::new(rows.to_vec());
            if choices.rows.iter().any(|r| r.open() && !r.choice.takes_over()) {
                return None;
            }
            takeovers = choices.takeovers();
        }
        Some((!pathenv::bin_on_path(&self.paths), takeovers))
    }

    pub(super) fn auto_update(&mut self) -> Task<Message> {
        let apps: Vec<App> = self
            .pending
            .iter()
            .filter(|u| self.config.auto_update.contains(&u.id) && !self.busy.contains_key(&u.id))
            .filter_map(|u| self.index.app(&u.id).cloned())
            .collect();
        if apps.is_empty() {
            return Task::none();
        }
        for a in &apps {
            self.busy.insert(a.id().to_string(), "Preparing…");
        }
        let ids: Vec<String> = apps.iter().map(|a| a.id().to_string()).collect();
        let plan = self.planner();
        work(
            move || {
                apps.iter()
                    .map(|a| plan(a).map_err(|e| format!("{}: {e}", a.manifest.name)))
                    .collect()
            },
            move |plans| Message::AutoPlans(ids.clone(), plans),
        )
    }

    pub(super) fn update_self(&mut self) -> Task<Message> {
        let (Some(release), Some(exe)) = (self.own_release().cloned(), self.exe.clone()) else {
            return Task::none();
        };
        if self.own_update != OwnUpdate::Idle {
            return Task::none();
        }
        self.own_update = OwnUpdate::Running;
        self.own_run = Some(own::OwnRun::new());
        let (paths, platform) = (self.paths.clone(), self.host.platform);
        let (url, index) = (self.config.registry_url.clone(), self.index.clone());
        watch(
            move |report| {
                // EXTERNAL: `brew upgrade` installs the version in its own cask or formula and cannot be asked for another.
                let release = self_update::newest(&paths, &url, &index, &release);
                self_update::update(
                    &release,
                    self_update::Edition::App,
                    platform,
                    &exe,
                    &paths,
                    false,
                    &mut |p| report(p),
                )
                .map_err(|e| e.to_string())
            },
            Message::OwnProgress,
            Message::SelfUpdated,
        )
    }

    fn ask_homebrew(&self) -> Task<Message> {
        if !self.by_homebrew() || self_update::available(&self.index, VERSION).is_none() {
            return Task::none();
        }
        let (index, managed) = (self.index.clone(), self.managed.clone());
        work(
            move || self_update::offered(&index, VERSION, managed.as_ref()),
            Message::HomebrewOffer,
        )
    }

    pub(super) fn auto_update_all(&mut self) -> Task<Message> {
        let own = if self.config.auto_update.contains(self_update::ID) && self.own_managed().is_none() {
            self.update_self()
        } else {
            Task::none()
        };
        Task::batch([own, self.auto_update()])
    }

    pub(super) fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.paths) {
            self.notify(format!("Could not save settings: {e}"), true);
        }
    }

    fn planned(&mut self, ids: &[String]) {
        self.busy.retain(|id, s| *s != "Preparing…" || !ids.contains(id));
    }

    fn ask(&mut self, dialog: Dialog) -> Task<Message> {
        self.waiting.push_back(dialog);
        self.show_next()
    }

    fn show_next(&mut self) -> Task<Message> {
        if self.modal() {
            return Task::none();
        }
        self.dialog = self.waiting.pop_front();
        match self.dialog {
            Some(_) => iced::widget::operation::focus(iced::widget::Id::new("dialog")),
            None => Task::none(),
        }
    }

    fn modal(&self) -> bool {
        self.dialog.is_some() || self.run.as_ref().is_some_and(|r| !r.hidden)
    }

    fn escape(&mut self) -> Task<Message> {
        let close = if self.dialog.is_some() {
            Message::Cancel
        } else if let Some(run) = self.run.as_ref().filter(|r| !r.hidden) {
            match run.summary {
                Some(_) => Message::CloseRun,
                None => Message::HideRun,
            }
        } else if let Some(walk) = &self.walk {
            Message::Onboard(walk.way_out())
        } else if self.features_open {
            Message::ToggleFeatures
        } else if self.detail.is_some() {
            Message::Back
        } else {
            return Task::none();
        };
        self.update(close)
    }

    fn receipt_gone(&mut self, id: &str, res: Result<String, String>) -> Task<Message> {
        self.busy.remove(id);
        self.plans.remove(id);
        self.receipts = receipts::load_all(&self.paths);
        self.refresh_updates();
        match res {
            Ok(m) => self.notify(m, false),
            Err(e) => self.notify(e, true),
        }
        let open = self.detail.clone().map_or_else(Task::none, |id| self.plan(id));
        Task::batch([open, self.show_next()])
    }

    fn started(&mut self, id: &str, label: &'static str) -> bool {
        if self.busy.contains_key(id) {
            let name = self.receipt(id).map_or(id, |r| r.name.as_str());
            self.notify(format!("Already in progress: {name}."), false);
            return false;
        }
        self.busy.insert(id.to_string(), label);
        true
    }

    pub(super) fn answer_start_menu(&mut self) {
        self.config.start_menu_answered = true;
        self.save_config();
    }

    fn answer_star(&mut self) {
        self.star_offer = None;
        self.config.star_asked = true;
        self.save_config();
    }

    pub(super) fn notify(&mut self, msg: impl Into<String>, error: bool) {
        self.notice = Some((msg.into(), error));
    }

    fn plan(&self, id: String) -> Task<Message> {
        let Some(app) = self.index.app(&id).cloned().filter(|_| !self.plans.contains_key(&id)) else {
            return Task::none();
        };
        let plan = self.planner();
        work(move || plan(&app), move |r| Message::Planned(id.clone(), r))
    }

    pub(super) fn planner(&self) -> impl Fn(&App) -> Result<Plan, String> + Send + 'static {
        let (host, config, installed) = (self.host.clone(), self.config.clone(), self.receipts.clone());
        let (pulled, present) = (self.index.blocked.clone(), self.present.clone());
        move |app| {
            let receipt = installed.iter().find(|r| r.id == app.id());
            if let Some(here) = Self::copy_to_manage(&config, receipt, &present, app)
                && let Some(managed) =
                    Self::manage_or_stop(app, here, here.manager.has_installed(&here.package), &pulled)
            {
                return managed;
            }
            install::plan_for(app, &host, &config, receipt, &pulled).map_err(|e| dates::in_text(&e.to_string()))
        }
    }

    pub(super) fn manage_or_stop(
        app: &App,
        here: &oxidize::Present,
        has: Result<bool, rustyard_core::pkgmgr::TimedOut>,
        pulled: &[rustyard_core::policy::Block],
    ) -> Option<Result<Plan, String>> {
        match has {
            Ok(true) => Some(install::adopt(app, here, pulled).map_err(|e| dates::in_text(&e.to_string()))),
            Ok(false) => None,
            Err(rustyard_core::pkgmgr::TimedOut) => Some(Err(install::no_answer(here.manager, &app.manifest.name))),
        }
    }

    pub(super) fn copy_to_manage<'a>(
        config: &Config,
        receipt: Option<&Receipt>,
        present: &'a [oxidize::Present],
        app: &App,
    ) -> Option<&'a oxidize::Present> {
        if receipt.is_some() || !config.use_package_managers {
            return None;
        }
        present.iter().find(|p| p.id == app.id())
    }

    fn ask_package_managers(&self) -> Task<Message> {
        if !self.config.use_package_managers {
            return Task::none();
        }
        let (index, host) = (self.index.clone(), self.host.clone());
        work(move || oxidize::installed(&index.apps, &host).present, Message::Present)
    }

    fn sync(&mut self) -> Task<Message> {
        if self.syncing {
            return Task::none();
        }
        self.syncing = true;
        self.sync_status = "checking…".into();
        let (paths, url, index) = (self.paths.clone(), self.config.registry_url.clone(), self.index.clone());
        work(
            move || match registry::sync(&paths, &url, &index) {
                Ok(registry::SyncOutcome::Updated(i)) => Ok(Some(i)),
                Ok(registry::SyncOutcome::Unchanged) => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            Message::Synced,
        )
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Nav(p) => {
                self.page = p;
                self.shown = PAGE;
                self.detail = None;
                self.query.clear();
                self.clear_needs();
                if p == Page::Browse {
                    self.category = None;
                }
                return to_top();
            }
            Message::Onboard(act) => return self.walk_update(act),
            Message::Sort(s) => {
                self.sort = s;
                self.shown = PAGE;
                return to_top();
            }
            Message::DesktopOnly(on) => {
                self.desktop_only = on;
                self.shown = PAGE;
                return to_top();
            }
            Message::FilterSearch(filters) => {
                self.search_filters = filters;
                self.shown = PAGE;
                return to_top();
            }
            Message::ToggleCategories => {
                if self.page == Page::Browse && self.detail.is_none() && self.query.is_empty() {
                    self.categories_open = false;
                    self.page = Page::Discover;
                    self.clear_needs();
                    return to_top();
                } else {
                    self.categories_open = !self.categories_open;
                    if self.categories_open {
                        self.page = Page::Browse;
                        self.category = None;
                        self.detail = None;
                        self.query.clear();
                        self.clear_needs();
                        self.shown = PAGE;
                        return to_top();
                    }
                }
            }
            Message::Feature(at) => {
                let n = self.featured_apps().len().max(1);
                self.featured = at.unwrap_or(self.featured + 1) % n;
            }
            Message::More => self.shown = self.shown.saturating_add(PAGE),
            Message::Resized(w) => self.width = w,
            Message::AutoUpdate(id, on) => {
                if on {
                    self.config.auto_update.insert(id);
                } else {
                    self.config.auto_update.remove(&id);
                }
                self.save_config();
                if on {
                    return self.auto_update_all();
                }
            }
            Message::AutoPlans(ids, plans) => {
                self.planned(&ids);
                let mut errors = Vec::new();
                let (ready, held): (Vec<Plan>, Vec<Plan>) = plans
                    .into_iter()
                    .filter_map(|p| p.map_err(|e| errors.push(e)).ok())
                    .partition(install::unattended);
                let mut parts = Vec::new();
                if !held.is_empty() {
                    let names: Vec<&str> = held.iter().map(|p| p.name.as_str()).collect();
                    parts.push(format!(
                        "{} can’t update on its own (not a verified portable download). Update it from My apps.",
                        names.join(", ")
                    ));
                }
                if !errors.is_empty() {
                    let mut text = format!(
                        "Could not prepare an automatic update: {}",
                        errors
                            .iter()
                            .map(|e| e.trim_end().trim_end_matches('.'))
                            .collect::<Vec<_>>()
                            .join("; ")
                    );
                    if !text.ends_with(['.', '!', '?']) {
                        text.push('.');
                    }
                    parts.push(text);
                }
                if !parts.is_empty() {
                    self.notify(parts.join(" "), !errors.is_empty());
                }
                if !ready.is_empty() {
                    return self.run_plans(ready, true, false, Vec::new(), false);
                }
            }
            Message::Query(q) => {
                if q.trim().is_empty() {
                    self.clear_needs();
                }
                self.query = q;
                self.shown = PAGE;
                self.detail = None;
                self.page = Page::Discover;
                return to_top();
            }
            Message::FilterInstalled(q) => self.installed_query = q,
            Message::Escape => return self.escape(),
            Message::FocusSearch if self.modal() || self.walk.is_some() => {}
            Message::FocusSearch => {
                let id = iced::widget::Id::new(SEARCH);
                return Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::move_cursor_to_end(id),
                ]);
            }
            Message::Category(c) => {
                self.keep_needs_for(c.as_deref());
                self.category = c;
                self.shown = PAGE;
                self.page = Page::Browse;
                self.detail = None;
                self.query.clear();
                return to_top();
            }
            Message::Need(id) => self.toggle_need(id),
            Message::ClearNeeds => {
                self.clear_needs();
                self.shown = PAGE;
            }
            Message::IncludeUnknown(on) => self.include_unknown = on,
            Message::ToggleFeatures => {
                self.features_open = !self.features_open;
                self.feature_find.clear();
            }
            Message::FindFeature(words) => self.feature_find = words,
            Message::Open(id) => {
                if self.detail.is_none() {
                    self.list_offset = self.released_at.get();
                }
                self.detail = Some(id.clone());
                self.show_tech = false;
                return Task::batch([self.plan(id), to_top()]);
            }
            Message::Back if self.detail.is_none() || self.modal() || self.walk.is_some() => {}
            Message::Back => {
                self.detail = None;
                return scroll_to(self.list_offset);
            }
            Message::ToggleTech => self.show_tech = !self.show_tech,
            Message::Planned(id, plan) => {
                self.plans.insert(id, plan);
            }
            Message::Install(ids, intent) => {
                if let (Intent::Replace, [id]) = (intent, ids.as_slice())
                    && self.receipt(id).is_some()
                {
                    let id = id.clone();
                    return work(replace::blocked, move |b| Message::ReplaceReady(id.clone(), b));
                }
                let apps: Vec<App> = ids
                    .iter()
                    .filter(|id| !self.busy.contains_key(id.as_str()))
                    .filter_map(|id| self.index.app(id).cloned())
                    .collect();
                if apps.is_empty() {
                    return Task::none();
                }
                for a in &apps {
                    self.busy.insert(a.id().to_string(), "Preparing…");
                }
                let ids: Vec<String> = apps.iter().map(|a| a.id().to_string()).collect();
                let plan = self.planner();
                return work(
                    move || {
                        let plans = apps
                            .iter()
                            .map(|a| plan(a).map_err(|e| format!("{}: {e}", a.manifest.name)))
                            .collect();
                        let blocked = (intent == Intent::Replace).then(replace::blocked).flatten();
                        (plans, blocked)
                    },
                    move |(plans, blocked)| Message::PlansReady(ids.clone(), plans, intent, blocked),
                );
            }
            Message::ReplaceReady(id, blocked) => {
                let name = self.receipt(&id).map_or(id.clone(), |r| r.name.clone());
                let row = self.takeover_row(&id, &name, true);
                return self.ask(Dialog::Replace {
                    choices: Choices::new(vec![row]),
                    blocked,
                });
            }
            Message::Choose(i, choice) => match &mut self.dialog {
                Some(Dialog::Install {
                    choices: Some(choices), ..
                })
                | Some(Dialog::Replace { choices, .. }) => choices.set(i, choice),
                _ => {}
            },
            Message::Step(run, i, step) => {
                if let Some(r) = self.run.as_mut().filter(|r| r.id == run) {
                    r.advance(i, step);
                }
            }
            Message::Tick(at) => {
                self.now = at;
                self.walk_tick();
                if self.frames < 2 {
                    self.frames += 1;
                    if self.frames == 2 {
                        crate::renderer::confirm_started();
                    }
                }
            }
            Message::HideRun => {
                if let Some(r) = &mut self.run {
                    r.hidden = true;
                }
                return self.show_next();
            }
            Message::CloseRun => {
                self.run = None;
                return self.show_next();
            }
            Message::Restore(id) => {
                let paths = self.paths.clone();
                self.busy.insert(id.clone(), "Restoring…");
                return work(
                    move || {
                        let r = replace::restore(&paths, &id).map_err(|e| e.to_string());
                        (id, r)
                    },
                    |(id, r)| Message::Renamed(id, r),
                );
            }
            Message::Renamed(id, r) => {
                self.busy.remove(&id);
                self.receipts = receipts::load_all(&self.paths);
                match r {
                    Ok(m) => self.notify(m, false),
                    Err(e) => self.notify(e, true),
                }
                return self.show_next();
            }
            Message::Copy(s) => return iced::clipboard::write(s),
            Message::PlansReady(ids, plans, intent, blocked) => {
                let mut ok = Vec::new();
                let mut errors = Vec::new();
                for p in plans {
                    match p {
                        Ok(p) => ok.push(p),
                        Err(e) => errors.push(e),
                    }
                }
                self.planned(&ids);
                if !errors.is_empty() {
                    self.notify(errors.join("\n"), true);
                }
                if !ok.is_empty() {
                    let rows: Vec<takeover::Row> = ok
                        .iter()
                        .map(|p| {
                            if p.is_automatic() {
                                self.takeover_row(&p.id, &p.name, false)
                            } else {
                                takeover::Row::fixed(&p.id, &p.name)
                            }
                        })
                        .collect();
                    let replace = intent == Intent::Replace && rows.iter().any(takeover::Row::open);
                    if let Some((add_path, takeovers)) = self.no_questions(&ok, &rows, replace, blocked.as_deref()) {
                        return self.run_plans(ok, intent == Intent::Update, add_path, takeovers, false);
                    }
                    let mut choices = replace.then(|| Choices::new(rows));
                    if let (Some(c), [_]) = (&mut choices, ok.as_slice()) {
                        c.set(0, Choice::Redirect);
                    }
                    return self.ask(Dialog::Install {
                        plans: ok,
                        update: intent == Intent::Update,
                        add_path: !pathenv::bin_on_path(&self.paths),
                        choices,
                        blocked,
                    });
                }
            }
            Message::Cancel => {
                self.dialog = None;
                return self.show_next();
            }
            Message::SetAddPath(on) => {
                if let Some(Dialog::Install { add_path, .. }) = &mut self.dialog {
                    *add_path = on;
                }
            }
            Message::Confirm => match self.dialog.take() {
                Some(Dialog::Install {
                    plans,
                    update,
                    add_path,
                    choices,
                    ..
                }) => {
                    let takeovers = choices.map(|c| c.takeovers()).unwrap_or_default();
                    return self.run_plans(plans, update, add_path, takeovers, true);
                }
                Some(Dialog::Replace { choices, .. }) => {
                    let Some((id, names, mode)) = choices.takeovers().into_iter().next() else {
                        return self.show_next();
                    };
                    let Some(app) = self.index.app(&id).cloned() else {
                        return self.show_next();
                    };
                    if !self.started(&id, "Replacing…") {
                        return self.show_next();
                    }
                    let paths = self.paths.clone();
                    return work(
                        move || {
                            replace::apply(&paths, &app, &names, mode)
                                .map(|done| done.said)
                                .map_err(|e| e.to_string())
                        },
                        move |r| Message::Renamed(id.clone(), r),
                    );
                }
                Some(Dialog::Uninstall(r)) => {
                    if !self.started(&r.id, "Removing…") {
                        return self.show_next();
                    }
                    let paths = self.paths.clone();
                    let id = r.id.clone();
                    return work(
                        move || {
                            install::uninstall(&r, &paths, false)
                                .map(|out| {
                                    let mut msg = if out.partial {
                                        out.headline(&r.name)
                                    } else {
                                        format!("{} was uninstalled.", r.name)
                                    };
                                    if let Some(m) = out.message {
                                        msg = format!("{msg} {m}");
                                    }
                                    for k in out.kept {
                                        msg = format!(
                                            "{msg} Left in place, because it is not Rustyard's: {}",
                                            k.display()
                                        );
                                    }
                                    msg
                                })
                                .map_err(|e| e.to_string())
                        },
                        move |res| Message::Uninstalled(id.clone(), res),
                    );
                }
                None => {}
            },
            Message::Done {
                run,
                update,
                installs: results,
                notes,
            } => {
                let total = results.len();
                let first_new = results.iter().find_map(|(id, r)| {
                    let r = r.as_ref().ok()?;
                    let finished = !matches!(r.method, Method::Assisted { .. });
                    (finished && self.receipt(id).is_none() && self.unmanaged(id).is_none()).then(|| r.name.clone())
                });
                if !self.config.star_asked && self.star_offer.is_none() {
                    self.star_offer = first_new;
                }
                let mut installed = Vec::new();
                let mut failed = Vec::new();
                for (id, r) in results {
                    self.busy.remove(&id);
                    self.plans.remove(&id);
                    match r {
                        Ok(r) => installed.push(r),
                        Err(e) => {
                            let name = self.index.app(&id).map_or(id, |a| a.manifest.name.clone());
                            failed.push((name, e));
                        }
                    }
                }
                if let Some(w) = &mut self.walk {
                    w.note(&notes);
                }
                let (mut line, hint) = summary(&installed, &failed, total, update, &self.receipts);
                if let ([r], []) = (installed.as_slice(), failed.as_slice())
                    && self.unmanaged(&r.id).is_some()
                    && redirected(r).is_empty()
                {
                    line = format!("Rustyard now manages {}.", r.name);
                }
                self.receipts = receipts::load_all(&self.paths);
                self.refresh_updates();
                let watching = self.run.as_ref().is_some_and(|r| r.id == run && !r.hidden);
                if let Some(r) = self.run.as_mut().filter(|r| r.id == run) {
                    r.summary = Some((hint.clone(), notes.clone()));
                }
                if !watching {
                    if self.run.as_ref().is_some_and(|r| r.id == run) {
                        self.run = None;
                    }
                    let mut toast = format!("{line}{hint}");
                    for n in &notes {
                        toast = format!("{toast} {n}");
                    }
                    let error = !failed.is_empty() || !notes.is_empty();
                    self.notify(toast, error);
                }
                let open = self.detail.clone().map_or_else(Task::none, |id| self.plan(id));
                return Task::batch([open, self.show_next()]);
            }
            Message::AskUninstall(id) => {
                if let Some(r) = self.receipt(&id).cloned() {
                    return self.ask(Dialog::Uninstall(Box::new(r)));
                }
            }
            Message::StopManaging(id) => {
                let Some(r) = self.receipt(&id).cloned() else {
                    return Task::none();
                };
                if !self.started(&id, "Letting go…") {
                    return Task::none();
                }
                let paths = self.paths.clone();
                return work(
                    move || install::stop_managing(&r, &paths).map_err(|e| e.to_string()),
                    move |res| Message::Unmanaged(id.clone(), res),
                );
            }
            Message::Unmanaged(id, res) => {
                if res.is_ok()
                    && let Some(Method::Package { manager, package, .. }) = self.receipt(&id).map(|r| r.method.clone())
                {
                    self.present.retain(|p| p.id != id);
                    self.present.push(oxidize::Present {
                        id: id.clone(),
                        manager,
                        package,
                    });
                }
                return self.receipt_gone(&id, res);
            }
            Message::Uninstalled(id, res) => {
                if res.is_ok() {
                    self.present.retain(|p| p.id != id);
                }
                return self.receipt_gone(&id, res);
            }
            Message::Launch(id) => {
                if let Some(r) = self.receipt(&id)
                    && let Err(e) = install::launch(r, self.index.app(&id))
                {
                    self.notify(e.to_string(), true);
                }
            }
            Message::Url(u) => {
                if !open_url(&u) {
                    self.notify(
                        format!("No browser opened the link, so it was copied instead: {u}. Check your default browser in system settings."),
                        true,
                    );
                    return iced::clipboard::write(u);
                }
            }
            Message::Sync => {
                self.auto_updated = false;
                return self.sync();
            }
            Message::Recheck => {
                let next = work(|| std::thread::sleep(RECHECK), |()| Message::Recheck);
                return Task::batch([self.sync(), next]);
            }
            Message::Synced(r) => {
                self.syncing = false;
                match r {
                    Ok(Some(i)) => {
                        self.index = Arc::new(i);
                        let category = self.list_category().map(str::to_string);
                        self.keep_needs_for(category.as_deref());
                        self.refresh_updates();
                        self.plans.clear();
                        self.sync_status = "updated".into();
                        self.auto_updated = true;
                        let open = self.detail.clone().map_or_else(Task::none, |id| self.plan(id));
                        let scan = match &self.walk {
                            Some(w) if w.scanned() => Task::none(),
                            _ => Task::done(Message::Scan),
                        };
                        return Task::batch([
                            self.load_missing_icons(),
                            self.remove_unused_icons(),
                            self.auto_update_all(),
                            open,
                            self.ask_homebrew(),
                            scan,
                        ]);
                    }
                    Ok(None) => {
                        self.sync_status = "up to date".into();
                        let checked = Task::batch([self.load_missing_icons(), self.ask_homebrew()]);
                        if !self.auto_updated {
                            self.auto_updated = true;
                            return Task::batch([self.auto_update_all(), checked]);
                        }
                        return checked;
                    }
                    Err(_) => self.sync_status = "offline, using cached".into(),
                }
            }
            Message::Scan => {
                let index = self.index.clone();
                let programs = work(
                    move || {
                        oxidize::scan(&index)
                            .into_iter()
                            .map(|f| Found {
                                incumbent: f.incumbent.name.clone(),
                                path: f.found_at.display().to_string(),
                                commands: f.commands.clone(),
                                alternatives: f
                                    .alternatives
                                    .iter()
                                    .map(|(a, rel, n)| (a.id().to_string(), *rel, n.map(str::to_string)))
                                    .collect(),
                                partial: f.partial_rust.iter().map(|a| a.id().to_string()).collect(),
                            })
                            .collect()
                    },
                    Message::Scanned,
                );
                return Task::batch([programs, self.ask_package_managers()]);
            }
            Message::Present(present) => {
                self.present = present;
                self.plans.clear();
                return self.detail.clone().map_or_else(Task::none, |id| self.plan(id));
            }
            Message::Scanned(_) if self.walk.as_ref().is_some_and(onboard::Walk::scanned) => {}
            Message::Scanned(found) => {
                self.found = Some(found);
                self.walk_scanned();
            }
            Message::Pick(id, on) => {
                if on {
                    self.picked.insert(id);
                } else {
                    self.picked.remove(&id);
                }
            }
            Message::SetTheme(t) => {
                self.config.theme = t;
                self.save_config();
            }
            Message::UsePackageManagers(on) => {
                self.config.use_package_managers = on;
                self.plans.clear();
                self.save_config();
                return self.ask_package_managers();
            }
            Message::InstallWith(choice) => {
                self.config.install_with = choice;
                self.plans.clear();
                self.save_config();
            }
            Message::StartMenu(on) => {
                let paths = self.paths.clone();
                self.answer_start_menu();
                return work(
                    move || {
                        if on {
                            start_menu::add_own(&paths)
                        } else {
                            start_menu::remove_own(&paths)
                        }
                        .map(|()| start_menu::own_state(&paths))
                        .map_err(|e| e.to_string())
                    },
                    Message::StartMenuDone,
                );
            }
            Message::SkipStartMenu => self.answer_start_menu(),
            Message::StarRustyard => {
                self.answer_star();
                return self.update(Message::Url(REPO.to_string()));
            }
            Message::SkipStar => self.answer_star(),
            Message::InstallSelf => {
                let Some(exe) = self.exe.clone() else {
                    return Task::none();
                };
                let paths = self.paths.clone();
                return work(
                    move || {
                        self_install::install(&paths, VERSION, &exe)
                            .map(|i| i.exe)
                            .map_err(|e| e.to_string())
                    },
                    Message::SelfInstalled,
                );
            }
            Message::SelfInstalled(Ok(exe)) => {
                self.answer_start_menu();
                if std::process::Command::new(&exe).spawn().is_ok() {
                    return iced::exit();
                }
                self.installable = false;
                self.notify("Rustyard is installed. Open it from the Start menu.", false);
            }
            Message::SelfInstalled(Err(e)) => self.notify(e, true),
            Message::UpdateSelf => return self.update_self(),
            Message::OwnProgress(p) => {
                if let Some(run) = &mut self.own_run {
                    run.take(p);
                }
            }
            Message::ToggleOwnLog => {
                if let Some(run) = &mut self.own_run {
                    run.open = !run.open;
                }
            }
            Message::HomebrewOffer(r) => self.homebrew_offer = r,
            Message::SelfUpdated(r) => {
                let r = r.map(drop);
                if let Some(run) = &mut self.own_run {
                    run.end(r.clone());
                }
                match r {
                    Ok(()) => self.own_update = OwnUpdate::Done,
                    Err(_) => {
                        self.own_update = OwnUpdate::Idle;
                        self.notify("Rustyard was not updated. My apps shows what went wrong.", true);
                    }
                }
            }
            Message::Restart => {
                let started = self.exe.as_ref().map(|exe| std::process::Command::new(exe).spawn());
                match started {
                    Some(Ok(_)) => return iced::exit(),
                    _ => self.notify("Rustyard could not restart. Close it and open it again.", true),
                }
            }
            Message::StartMenuDone(r) => match r {
                Ok(state) => {
                    self.start_menu = Some(state);
                    let done = match state {
                        Own::Missing => "Rustyard is no longer in the Start menu.",
                        Own::Scoop => "Rustyard's own entry is gone. Scoop's, under Scoop Apps, stays.",
                        _ => "Rustyard is in the Start menu. Search for it there.",
                    };
                    self.notify(done, false);
                }
                Err(e) => self.notify(e, true),
            },
            Message::AddPath => {
                let paths = self.paths.clone();
                return work(
                    move || pathenv::add_bin_to_path(&paths).map_err(|e| e.to_string()),
                    Message::PathAdded,
                );
            }
            Message::PathAdded(r) => {
                self.path_status = Some(match r {
                    Ok(m) | Err(m) => m,
                })
            }
            Message::SystemTheme(mode) => self.system_dark = Some(mode == Mode::Dark),
            Message::Nothing => {}
            Message::Dismiss => self.notice = None,
            Message::Progress(id, p) => {
                self.progress.insert(id, p);
            }
            Message::Window(op) => return chrome::apply(op),
            Message::Icons(list) => self.icons.extend(list.into_iter().map(|(url, h)| (url, Some(h)))),
            Message::IconsLoaded => self.icon_loads = self.icon_loads.saturating_sub(1),
        }
        Task::none()
    }
}

fn after(r: &Receipt, app: &App) -> Option<String> {
    let latest = app.meta.latest_version.as_deref();
    if let Some(behind) = latest.and_then(|l| install::behind(r, l)) {
        return Some(behind);
    }
    match &r.method {
        Method::Assisted { .. } => Some("Finish the installation in the installer window.".into()),
        Method::Package { manager, .. } => Some(format!("Installed with {}.", manager.label())),
        Method::Managed { .. } => None,
    }
}

fn summary(
    installed: &[Receipt],
    failed: &[(String, String)],
    total: usize,
    update: bool,
    before: &[Receipt],
) -> (String, String) {
    let done = if update { "updated" } else { "installed" };
    let unchanged = |r: &Receipt| update && before.iter().any(|b| b.id == r.id && b.version == r.version);
    let terminal = installed.iter().any(|r| !r.gui && !r.executables.is_empty());
    let assisted: Vec<&str> = installed
        .iter()
        .filter(|r| matches!(r.method, Method::Assisted { .. }))
        .map(|r| r.name.as_str())
        .collect();
    let line = match (installed, failed) {
        ([r], []) if !update && !redirected(r).is_empty() => {
            let names = redirected(r);
            format!("{} is {done}. Typing {} now opens it.", r.name, names.join(" or "))
        }
        ([r], []) if unchanged(r) => already_newest(r),
        ([r], []) => format!("{} is {done}.", r.name),
        (_, []) => {
            let same: Vec<&str> = installed
                .iter()
                .filter(|r| unchanged(r))
                .map(|r| r.name.as_str())
                .collect();
            match installed.len() - same.len() {
                _ if same.is_empty() => format!("{} apps {done}.", installed.len()),
                0 => format!("Nothing newer for {}.", same.join(", ")),
                1 => format!("1 app {done}. Nothing newer for {}.", same.join(", ")),
                n => format!("{n} apps {done}. Nothing newer for {}.", same.join(", ")),
            }
        }
        ([], [(id, e)]) if total == 1 => format!("{id} was not {done}: {e}"),
        _ => format!(
            "{} of {total} {done}; {} failed.",
            installed.len(),
            failed.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(", ")
        ),
    };
    let mut hint = String::new();
    if terminal && !update {
        hint.push_str(if installed.len() == 1 {
            " Open a new terminal to use it."
        } else {
            " Open a new terminal to use them."
        });
    }
    if !assisted.is_empty() {
        hint.push_str(&format!(" Finish {} in its installer window.", assisted.join(", ")));
    }
    (line, hint)
}

pub(super) fn redirected(r: &Receipt) -> Vec<&str> {
    r.replaces
        .iter()
        .filter(|t| t.mode == NameMode::Redirect)
        .map(|t| t.command.as_str())
        .collect()
}

fn already_newest(r: &Receipt) -> String {
    let current = version::titled(&r.name, &r.version);
    match &r.method {
        Method::Package { manager, .. } => {
            format!("{current} is already the newest version {} has.", manager.label())
        }
        _ => format!("{current} is already the newest version."),
    }
}

fn rename_note(applied: rustyard_core::Result<replace::Applied>) -> Option<String> {
    match applied {
        Err(e) => Some(e.to_string()),
        Ok(done) => done.blocked.then(short_blocked),
    }
}

fn take_over(
    paths: &Paths,
    id: &str,
    applied: rustyard_core::Result<replace::Applied>,
    receipt: &mut Receipt,
) -> Option<String> {
    let note = rename_note(applied);
    if note.is_none()
        && let Some(saved) = receipts::load(paths, id)
    {
        *receipt = saved;
    }
    note
}

pub(super) fn short_blocked() -> String {
    "PowerShell blocks profile scripts here, so the old names still open the old programs there.".into()
}

#[cfg(test)]
mod rename_note_tests;
#[cfg(test)]
mod summary_tests;
