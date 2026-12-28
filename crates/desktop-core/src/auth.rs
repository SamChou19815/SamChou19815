//! Native sign-in gate with owner / whitelist access policies, matching
//! `AuthGate.tsx`, `useOwnerAllowlist.ts` and `useWhitelist.ts`.

use iced::font::Weight;
use iced::widget::{button, column, container, text, text_input};
use iced::{Element, Length, Task};

use crate::supabase::{remove_session_file, SignUpOutcome, Supabase};
use crate::theme::{self, BannerKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessPolicy {
    OwnerOnly,
    WhitelistTable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthPhase {
    Checking,
    SignedOut,
    CheckingAccess,
    Ready,
    Denied,
}

#[derive(Debug, Clone)]
pub enum AuthMsg {
    EmailChanged(String),
    PasswordChanged(String),
    ToggleMode,
    Submit,
    Bootstrap(Result<Option<Supabase>, String>),
    SessionReady(Result<Supabase, String>),
    SignUpDone(Result<SignUpOutcome, String>),
    PolicyDone(Result<(Supabase, String, bool), String>),
    SignOut,
}

pub struct AuthState {
    pub client: Option<Supabase>,
    pub phase: AuthPhase,
    pub email_input: String,
    pub password_input: String,
    pub sign_up_mode: bool,
    pub allow_sign_up: bool,
    pub policy: AccessPolicy,
    pub busy: bool,
    pub error: Option<String>,
    pub info: Option<String>,
    pub signed_in_email: Option<String>,
    redirect_url: String,
}

fn policy_task(client: Supabase, policy: AccessPolicy) -> Task<AuthMsg> {
    let check_client = client.clone();
    Task::perform(
        async move {
            let email = check_client.email().await.unwrap_or_default();
            let allowed = match policy {
                AccessPolicy::OwnerOnly => check_client.is_owner().await,
                AccessPolicy::WhitelistTable => check_client
                    .check_whitelist()
                    .await
                    .map_err(|e| e.to_string())?,
            };
            Ok((client, email, allowed))
        },
        AuthMsg::PolicyDone,
    )
}

impl AuthState {
    pub fn new(
        policy: AccessPolicy,
        allow_sign_up: bool,
        redirect_url: &str,
    ) -> (Self, Task<AuthMsg>) {
        let state = Self {
            client: None,
            phase: AuthPhase::Checking,
            email_input: String::new(),
            password_input: String::new(),
            sign_up_mode: false,
            allow_sign_up,
            policy,
            busy: false,
            error: None,
            info: None,
            signed_in_email: None,
            redirect_url: redirect_url.to_string(),
        };
        (state, Self::bootstrap_task())
    }

    pub fn bootstrap_task() -> Task<AuthMsg> {
        Task::perform(
            async {
                Supabase::connect_existing()
                    .await
                    .map_err(|e| e.to_string())
            },
            AuthMsg::Bootstrap,
        )
    }

    pub fn is_ready(&self) -> bool {
        self.phase == AuthPhase::Ready && self.client.is_some()
    }

    pub fn update(&mut self, msg: AuthMsg) -> Task<AuthMsg> {
        match msg {
            AuthMsg::EmailChanged(v) => {
                self.email_input = v;
                Task::none()
            }
            AuthMsg::PasswordChanged(v) => {
                self.password_input = v;
                Task::none()
            }
            AuthMsg::ToggleMode => {
                self.sign_up_mode = !self.sign_up_mode;
                self.error = None;
                self.info = None;
                Task::none()
            }
            AuthMsg::Submit => {
                if self.busy || self.phase == AuthPhase::Checking {
                    return Task::none();
                }
                let email = self.email_input.trim().to_string();
                let password = self.password_input.clone();
                if email.is_empty() || password.is_empty() {
                    self.error = Some("Email and password are required.".to_string());
                    return Task::none();
                }
                self.busy = true;
                self.error = None;
                self.info = None;
                if self.sign_up_mode {
                    let redirect = self.redirect_url.clone();
                    Task::perform(
                        async move {
                            Supabase::sign_up(&email, &password, &redirect)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        AuthMsg::SignUpDone,
                    )
                } else {
                    Task::perform(
                        async move {
                            Supabase::sign_in(&email, &password)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        AuthMsg::SessionReady,
                    )
                }
            }
            AuthMsg::Bootstrap(Ok(Some(client))) => {
                self.phase = AuthPhase::CheckingAccess;
                policy_task(client, self.policy)
            }
            AuthMsg::Bootstrap(Ok(None)) => {
                self.phase = AuthPhase::SignedOut;
                Task::none()
            }
            AuthMsg::Bootstrap(Err(e)) => {
                self.phase = AuthPhase::SignedOut;
                self.error = Some(e);
                Task::none()
            }
            AuthMsg::SessionReady(Ok(client)) => {
                self.busy = false;
                self.password_input.clear();
                self.phase = AuthPhase::CheckingAccess;
                policy_task(client, self.policy)
            }
            AuthMsg::SessionReady(Err(e)) => {
                self.busy = false;
                self.phase = AuthPhase::SignedOut;
                self.error = Some(e);
                Task::none()
            }
            AuthMsg::SignUpDone(Ok(SignUpOutcome::SignedIn(client))) => {
                self.update(AuthMsg::SessionReady(Ok(client)))
            }
            AuthMsg::SignUpDone(Ok(SignUpOutcome::ConfirmationSent)) => {
                self.busy = false;
                self.sign_up_mode = false;
                self.password_input.clear();
                self.info = Some("Check your inbox for a confirmation link.".to_string());
                Task::none()
            }
            AuthMsg::SignUpDone(Err(e)) => {
                self.busy = false;
                self.error = Some(e);
                Task::none()
            }
            AuthMsg::PolicyDone(Ok((client, email, true))) => {
                self.client = Some(client);
                self.signed_in_email = Some(email);
                self.phase = AuthPhase::Ready;
                self.busy = false;
                self.error = None;
                Task::none()
            }
            AuthMsg::PolicyDone(Ok((client, email, false))) => {
                self.client = Some(client);
                self.signed_in_email = Some(email);
                self.phase = AuthPhase::Denied;
                self.busy = false;
                Task::none()
            }
            AuthMsg::PolicyDone(Err(e)) => {
                self.busy = false;
                self.phase = AuthPhase::SignedOut;
                self.error = Some(e);
                Task::none()
            }
            AuthMsg::SignOut => {
                let client = self.client.take();
                self.password_input.clear();
                self.phase = AuthPhase::SignedOut;
                self.signed_in_email = None;
                self.error = None;
                self.info = None;
                Task::perform(
                    async move {
                        if let Some(c) = client {
                            c.sign_out().await;
                        }
                        remove_session_file();
                    },
                    |_| AuthMsg::EmailChanged(String::new()),
                )
            }
        }
    }

    pub fn view<'a>(
        &'a self,
        dark: bool,
        title: &'a str,
        prompt: &'a str,
        denied_msg: &'a str,
    ) -> Element<'a, AuthMsg> {
        let t = theme::tokens(dark);
        let body: Element<'_, AuthMsg> = match self.phase {
            AuthPhase::Checking | AuthPhase::CheckingAccess => column![
                text(title)
                    .size(22)
                    .font(theme::font(Weight::Bold))
                    .color(t.text_primary),
                text("Loading…").size(14).color(t.text_secondary)
            ]
            .spacing(12)
            .into(),
            AuthPhase::Denied => column![
                text(title)
                    .size(22)
                    .font(theme::font(Weight::Bold))
                    .color(t.text_primary),
                container(text(denied_msg.to_string()).size(13).color(t.danger))
                    .padding(10)
                    .width(Length::Fill)
                    .style(move |_| theme::banner_soft(dark, BannerKind::Error)),
                button(text("Sign out").size(13))
                    .style(move |_, s| theme::push_button(dark, s))
                    .padding([6, 14])
                    .on_press(AuthMsg::SignOut),
            ]
            .spacing(14)
            .into(),
            AuthPhase::SignedOut | AuthPhase::Ready => {
                let mut col = column![
                    text(title)
                        .size(24)
                        .font(theme::font(Weight::Bold))
                        .color(t.text_primary),
                    text(prompt).size(13).color(t.text_secondary),
                ]
                .spacing(12);

                if let Some(err) = &self.error {
                    col = col.push(
                        container(text(err.clone()).size(13).color(t.danger))
                            .padding(10)
                            .width(Length::Fill)
                            .style(move |_| theme::banner_soft(dark, BannerKind::Error)),
                    );
                }
                if let Some(info) = &self.info {
                    col = col.push(
                        container(text(info.clone()).size(13).color(t.accent))
                            .padding(10)
                            .width(Length::Fill)
                            .style(move |_| theme::banner_soft(dark, BannerKind::Info)),
                    );
                }

                let email = text_input("Email", &self.email_input)
                    .id("auth-email")
                    .on_input(AuthMsg::EmailChanged)
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(9)
                    .size(14);
                let password = text_input("Password", &self.password_input)
                    .id("auth-password")
                    .secure(true)
                    .on_input(AuthMsg::PasswordChanged)
                    .on_submit(AuthMsg::Submit)
                    .style(move |_, s| theme::text_input_style(dark, s))
                    .padding(9)
                    .size(14);

                col = col
                    .push(labeled_field(dark, "Email", email.into()))
                    .push(labeled_field(dark, "Password", password.into()))
                    .push(
                        button(
                            text(if self.busy {
                                "…"
                            } else if self.sign_up_mode {
                                "Sign up"
                            } else {
                                "Sign in"
                            })
                            .size(13)
                            .font(theme::font(Weight::Semibold)),
                        )
                        .style(move |_, s| theme::primary_button(dark, s))
                        .padding([8, 20])
                        .width(Length::Fill)
                        .on_press_maybe(if self.busy {
                            None
                        } else {
                            Some(AuthMsg::Submit)
                        }),
                    );
                if self.allow_sign_up {
                    col = col.push(
                        button(
                            text(if self.sign_up_mode {
                                "Already have an account? Sign in"
                            } else {
                                "Create an account"
                            })
                            .size(13)
                            .color(t.accent),
                        )
                        .style(move |_, s| theme::link_button(dark, s))
                        .padding([4, 8])
                        .on_press(AuthMsg::ToggleMode),
                    );
                }
                col.into()
            }
        };

        container(
            container(body)
                .width(420)
                .padding(28)
                .style(move |_| theme::card(dark)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| theme::window_container(dark))
        .into()
    }
}

fn labeled_field<'a>(
    dark: bool,
    label: &'a str,
    input: Element<'a, AuthMsg>,
) -> Element<'a, AuthMsg> {
    let t = theme::tokens(dark);
    column![text(label).size(12).color(t.text_secondary), input]
        .spacing(5)
        .into()
}
