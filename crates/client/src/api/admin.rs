//! What only the admins of an instance ask. Everybody else is refused with `forbidden`.

use reqwest::Method;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::admin::{
    AccountPage, AccountQuery, AdminUser, ChangeInstance, ChangeInvite, ChangeStreaming, Cleanup,
    DiskRun, DiskStatus, InstanceSettings, InviteSummary, KnownFailures, NewInvite, Redemption,
    Reinstated, StorageStats, StreamingLimits, UpdateStatus,
};

use super::{Answer, Api, SLOW_PATIENCE};

/// What looking at the disk came to.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Sweep {
    /// What was done, or `None` if there was room enough.
    pub run: Option<DiskRun>,
    /// How full the disk is now.
    pub status: DiskStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Clean {
    dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_age_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_age_hours: Option<u32>,
}

impl Clean {
    const fn new(dry_run: bool) -> Self {
        Self {
            dry_run,
            max_age_days: None,
            max_age_hours: None,
        }
    }
}

impl Api {
    /// What went wrong lately, here and in the clients.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn known_failures(&self) -> Answer<KnownFailures> {
        self.get("/admin/diagnostics/failures").await
    }

    /// One page of the accounts there are.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn accounts(&self, query: &AccountQuery) -> Answer<AccountPage> {
        self.get(&accounts_path(query)).await
    }

    /// Makes somebody an admin, or takes that back.
    ///
    /// # Errors
    ///
    /// See `docs/systems/admin.md`: one admin stays, and bots cannot be one.
    pub async fn set_admin(&self, id: UserId, is_admin: bool) -> Answer<AdminUser> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Role {
            is_admin: bool,
        }
        let path = format!("/admin/users/{id}/role");
        self.ask(Method::PATCH, &path, Some(&Role { is_admin }))
            .await
    }

    /// Gives somebody a new password, which is the answer. Nobody can read it again.
    ///
    /// # Errors
    ///
    /// Refused for bots and for accounts that are gone.
    pub async fn reset_password(&self, id: UserId) -> Answer<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Reset {
            temporary_password: String,
        }
        let path = format!("/admin/users/{id}/reset-password");
        let reset: Reset = self.ask(Method::POST, &path, None::<&()>).await?;
        Ok(reset.temporary_password)
    }

    /// Deletes somebody's account.
    ///
    /// # Errors
    ///
    /// Refused for the own one, and for whoever owns a space.
    pub async fn delete_account_of(&self, id: UserId) -> Answer<()> {
        let path = format!("/admin/users/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// The invites that can be used, or all the others.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn invites(&self, is_archived: bool) -> Answer<Vec<InviteSummary>> {
        #[derive(Deserialize)]
        struct Invites {
            invites: Vec<InviteSummary>,
        }
        let status = if is_archived { "archived" } else { "active" };
        let answer: Invites = self.get(&format!("/admin/invites?status={status}")).await?;
        Ok(answer.invites)
    }

    /// Makes an invite.
    ///
    /// # Errors
    ///
    /// Says what is wrong with a value, such as `invite_expiry_past`.
    pub async fn create_invite(&self, new: &NewInvite) -> Answer<InviteSummary> {
        self.ask(Method::POST, "/admin/invites", Some(new)).await
    }

    /// Changes an invite.
    ///
    /// # Errors
    ///
    /// `invite_revoked`, or what is wrong with a value.
    pub async fn change_invite(&self, id: ItemId, change: &ChangeInvite) -> Answer<InviteSummary> {
        let path = format!("/admin/invites/{id}");
        self.ask(Method::PATCH, &path, Some(change)).await
    }

    /// Makes an invite useless.
    ///
    /// # Errors
    ///
    /// `invite_revoked` if somebody did already.
    pub async fn revoke_invite(&self, id: ItemId) -> Answer<InviteSummary> {
        #[derive(Deserialize)]
        struct Revoked {
            invite: InviteSummary,
        }
        let path = format!("/admin/invites/{id}/revoke");
        let answer: Revoked = self.ask(Method::POST, &path, None::<&()>).await?;
        Ok(answer.invite)
    }

    /// Makes an invite useful again.
    ///
    /// # Errors
    ///
    /// Refused if it could still not be used after the change.
    pub async fn reinstate_invite(&self, id: ItemId, change: &ChangeInvite) -> Answer<Reinstated> {
        let path = format!("/admin/invites/{id}/reinstate");
        self.ask(Method::POST, &path, Some(change)).await
    }

    /// Deletes an invite that cannot be used any more.
    ///
    /// # Errors
    ///
    /// Refused as long as it can be used.
    pub async fn delete_invite(&self, id: ItemId) -> Answer<()> {
        let path = format!("/admin/invites/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Who signed up with an invite.
    ///
    /// # Errors
    ///
    /// `invite_not_found`.
    pub async fn redemptions(&self, id: ItemId) -> Answer<Vec<Redemption>> {
        #[derive(Deserialize)]
        struct Redemptions {
            redemptions: Vec<Redemption>,
        }
        let path = format!("/admin/invites/{id}/redemptions");
        let answer: Redemptions = self.get(&path).await?;
        Ok(answer.redemptions)
    }

    /// What the instance runs, and whether there is a newer version. `again` lets the
    /// server look even if it did a moment ago.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin. Not knowing is an answer.
    pub async fn update_status(&self, again: bool) -> Answer<UpdateStatus> {
        let path = "/admin/instance/update-status";
        if again {
            self.get(&format!("{path}?refresh=true")).await
        } else {
            self.get(path).await
        }
    }

    /// Lets the server install the newest version. It goes away for a moment while that is
    /// done, so how far it is has to be asked.
    ///
    /// # Errors
    ///
    /// `updater_missing`, `update_running` or `update_not_needed`.
    pub async fn start_update(&self) -> Answer<UpdateStatus> {
        self.ask(Method::POST, "/admin/instance/update", None::<&()>)
            .await
    }

    /// What admins decided about the instance.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn instance_settings(&self) -> Answer<InstanceSettings> {
        self.get("/settings/instance").await
    }

    /// Decides something else.
    ///
    /// # Errors
    ///
    /// Says what is wrong with a value, such as `instance_name_length`.
    pub async fn change_instance(&self, change: &ChangeInstance) -> Answer<InstanceSettings> {
        self.ask(Method::PATCH, "/settings/instance", Some(change))
            .await
    }

    /// What admins decided about shared screens and cameras. Anybody can ask this.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn streaming_limits(&self) -> Answer<StreamingLimits> {
        self.get("/settings/streaming").await
    }

    /// Decides something else.
    ///
    /// # Errors
    ///
    /// Says what is wrong with a value, such as `streaming_min_bitrate_not_below_max`.
    pub async fn change_streaming(&self, change: &ChangeStreaming) -> Answer<StreamingLimits> {
        self.ask(Method::PATCH, "/settings/streaming", Some(change))
            .await
    }

    /// What the files of the instance take up.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn storage_stats(&self) -> Answer<StorageStats> {
        self.ask_within(
            SLOW_PATIENCE,
            Method::GET,
            "/admin/storage/stats",
            None::<&()>,
        )
        .await
    }

    /// Deletes the files nobody can see, or with `dry_run` only counts them.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn clean_storage(&self, dry_run: bool) -> Answer<Cleanup> {
        self.clean("/admin/storage/cleanup", &Clean::new(dry_run))
            .await
    }

    /// The same for files of messages that are at least so many days old.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn clean_old_media(&self, days: u32, dry_run: bool) -> Answer<Cleanup> {
        let request = Clean {
            max_age_days: Some(days),
            ..Clean::new(dry_run)
        };
        self.clean("/admin/storage/cleanup-media", &request).await
    }

    /// The same for uploads that stopped at least so many hours ago.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn clean_unfinished_uploads(&self, hours: u32, dry_run: bool) -> Answer<Cleanup> {
        let request = Clean {
            max_age_hours: Some(hours),
            ..Clean::new(dry_run)
        };
        self.clean("/admin/storage/cleanup-tus", &request).await
    }

    async fn clean(&self, path: &str, request: &Clean) -> Answer<Cleanup> {
        self.ask_within(SLOW_PATIENCE, Method::POST, path, Some(request))
            .await
    }

    /// How full the disk is, and what is done about it.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn disk_status(&self) -> Answer<DiskStatus> {
        self.get("/admin/storage/disk").await
    }

    /// Makes room now if the disk is too full.
    ///
    /// # Errors
    ///
    /// `disk_cleanup_disabled` until that is switched on.
    pub async fn sweep_disk(&self) -> Answer<Sweep> {
        let path = "/admin/storage/disk/sweep";
        self.ask_within(SLOW_PATIENCE, Method::POST, path, None::<&()>)
            .await
    }
}

fn accounts_path(query: &AccountQuery) -> String {
    let fields = [
        ("q", &query.q),
        ("page", &query.page),
        ("pageSize", &query.page_size),
        ("showDeleted", &query.show_deleted),
        ("role", &query.role),
        ("joinedAfter", &query.joined_after),
        ("joinedBefore", &query.joined_before),
        ("sort", &query.sort),
    ];
    let mut path = form_urlencoded::Serializer::for_suffix("/admin/users?".to_owned(), 13);
    for (name, value) in fields {
        if let Some(value) = value {
            path.append_pair(name, value);
        }
    }
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_for_accounts_has_only_what_was_chosen() {
        let query = AccountQuery {
            q: Some("a&b".to_owned()),
            page: Some("2".to_owned()),
            sort: Some("az".to_owned()),
            ..AccountQuery::default()
        };

        assert_eq!(accounts_path(&query), "/admin/users?q=a%26b&page=2&sort=az");
        assert_eq!(accounts_path(&AccountQuery::default()), "/admin/users?");
    }

    #[test]
    fn a_cleanup_says_an_age_only_where_there_is_one() {
        let json = |clean: &Clean| serde_json::to_value(clean).unwrap();
        let days = Clean {
            max_age_days: Some(90),
            ..Clean::new(true)
        };

        assert_eq!(
            json(&Clean::new(false)),
            serde_json::json!({ "dryRun": false })
        );
        assert_eq!(
            json(&days),
            serde_json::json!({ "dryRun": true, "maxAgeDays": 90 })
        );
    }
}
