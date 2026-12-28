//! Stickers: somebody's own, packs of friends and spaces, and the store.

use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::StatusCode,
    response::Response,
    routing::{delete, get, patch, post, put},
};
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::ErrorCode;
use veyvox_services::{
    AssetId,
    stickers::{
        AlbumView, Library, NewAlbum, NewPack, PackChange, PackDraft, PackFilter, PackId, PackItem,
        PackItemId, PackSearch, PackStatus, Sticker, StickerUpload, StorePack,
    },
};

use super::{Body, Caller, Done, Failed, Id, answer::Ids, caller::Guest, files, pictures};
use crate::Server;

pub fn routes() -> Router<Server> {
    Router::new()
        .merge(own())
        .merge(library())
        .merge(store())
        .merge(review())
}

fn own() -> Router<Server> {
    Router::new()
        .route("/stickers", get(list).post(upload))
        .route("/stickers/{id}", patch(rename).delete(remove))
        .route("/stickers/{id}/collect", post(collect))
}

fn library() -> Router<Server> {
    Router::new()
        .route("/sticker-library", get(open_library))
        .route("/spaces/{id}/sticker-pack", post(open_space_album))
        .route("/private-sticker-packs", post(create_album))
        .route(
            "/private-sticker-packs/{id}",
            patch(rename_album).delete(delete_album),
        )
        .route(
            "/private-sticker-packs/{id}/items/from-favorite",
            post(add_favorite),
        )
        .route("/sticker-library/packs/{id}/items", post(add_album_item))
        .route(
            "/sticker-library/packs/{id}/items/{item_id}",
            patch(rename_album_item).delete(remove_album_item),
        )
}

fn store() -> Router<Server> {
    Router::new()
        .route("/sticker-store/packs", get(browse))
        .route("/sticker-store/packs/{id}", get(open_pack))
        .route(
            "/sticker-store/packs/{id}/install",
            post(install).delete(uninstall),
        )
        .route("/sticker-store/my-packs", get(installed))
        .route("/sticker-packs", post(create_pack))
        .route("/sticker-packs/created", get(created))
        .route(
            "/sticker-packs/{id}",
            get(edit_pack).patch(change_pack).delete(delete_pack),
        )
        .route("/sticker-packs/{id}/items", post(add_pack_item))
        .route("/sticker-packs/{id}/items/order", put(order_items))
        .route(
            "/sticker-packs/{id}/items/{item_id}",
            delete(remove_pack_item),
        )
        .route("/sticker-packs/{id}/submit", post(submit))
        .route("/sticker-packs/{id}/new-version", post(start_version))
}

fn review() -> Router<Server> {
    Router::new()
        .route("/admin/sticker-packs", get(all_packs))
        .route("/admin/sticker-packs/reviews", get(reviews))
        .route("/admin/sticker-packs/{id}/approve", post(approve))
        .route("/admin/sticker-packs/{id}/reject", post(reject))
        .route("/admin/sticker-packs/{id}/status", post(set_status))
}

/// The pictures, which are files.
pub fn asset_routes() -> Router<Server> {
    Router::new().route("/stickers/assets/{name}", get(serve))
}

/// Reads a sticker somebody sends.
async fn read_sticker(
    server: &Server,
    request: Request,
) -> Result<(UserId, StickerUpload), Failed> {
    let (mut parts, body) = request.into_parts();
    let user_id = pictures::sender(&mut parts, server).await?;
    let most = server.app.max_sticker_size().await?;
    Ok((user_id, pictures::read(body, most).await?))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

#[derive(Serialize)]
struct NewStatus {
    success: bool,
    status: PackStatus,
}

impl From<PackStatus> for NewStatus {
    fn from(status: PackStatus) -> Self {
        Self {
            success: true,
            status,
        }
    }
}

/// `GET /api/stickers`.
async fn list(State(server): State<Server>, caller: Caller) -> Result<Json<Vec<Sticker>>, Failed> {
    Ok(Json(server.app.stickers_of(caller.id()).await?))
}

/// `POST /api/stickers`.
async fn upload(State(server): State<Server>, request: Request) -> Result<Json<Sticker>, Failed> {
    let (user_id, upload) = read_sticker(&server, request).await?;
    Ok(Json(server.app.upload_sticker(user_id, upload).await?))
}

#[derive(Deserialize)]
struct Collect {
    token: String,
    name: String,
}

/// `POST /api/stickers/:id/collect`.
async fn collect(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<AssetId>,
    Body(body): Body<Collect>,
) -> Result<Json<Sticker>, Failed> {
    let sticker = server
        .app
        .collect_sticker(caller.id(), id, &body.token, &body.name)
        .await?;
    Ok(Json(sticker))
}

/// `PATCH /api/stickers/:id`.
async fn rename(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<AssetId>,
    Body(body): Body<Name>,
) -> Result<Json<Sticker>, Failed> {
    let sticker = server
        .app
        .rename_sticker(caller.id(), id, &body.name)
        .await?;
    Ok(Json(sticker))
}

/// `DELETE /api/stickers/:id`.
async fn remove(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<AssetId>,
) -> Result<Done, Failed> {
    server.app.drop_sticker(caller.id(), id).await?;
    Ok(Done)
}

#[derive(Deserialize)]
struct Size {
    preview: Option<String>,
    thumb: Option<String>,
}

/// `GET /api/stickers/assets/:id.webp`: the picture, for whoever has the address.
async fn serve(
    State(server): State<Server>,
    Path(name): Path<String>,
    Query(size): Query<Size>,
    request: Request,
) -> Result<Response, Failed> {
    let id = asset_id(&name).ok_or(ErrorCode::StickerNotFound)?;
    let is_preview = size.preview.is_some() || size.thumb.is_some();
    let path = server.app.sticker_file(id, is_preview).await?;
    files::serve(request, &path, "image/webp").await
}

/// The picture in the name of its file.
pub(super) fn asset_id(name: &str) -> Option<AssetId> {
    name.strip_suffix(".webp")?.parse().ok()
}

/// `GET /api/sticker-library`.
async fn open_library(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Library>, Failed> {
    Ok(Json(server.app.sticker_library(caller.id()).await?))
}

/// `POST /api/spaces/:id/sticker-pack`.
async fn open_space_album(
    State(server): State<Server>,
    caller: Caller,
    Id(space_id): Id<SpaceId>,
) -> Result<(StatusCode, Json<AlbumView>), Failed> {
    let (album, is_new) = server.app.open_space_album(caller.id(), space_id).await?;
    let status = if is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(album)))
}

/// `POST /api/private-sticker-packs`.
async fn create_album(
    State(server): State<Server>,
    caller: Caller,
    Body(new): Body<NewAlbum>,
) -> Result<(StatusCode, Json<AlbumView>), Failed> {
    let album = server.app.create_album(caller.id(), new).await?;
    Ok((StatusCode::CREATED, Json(album)))
}

/// `PATCH /api/private-sticker-packs/:id`.
async fn rename_album(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    Body(body): Body<Name>,
) -> Result<Json<AlbumView>, Failed> {
    let album = server.app.rename_album(caller.id(), id, body.name).await?;
    Ok(Json(album))
}

/// `DELETE /api/private-sticker-packs/:id`.
async fn delete_album(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Done, Failed> {
    server.app.delete_album(caller.id(), id).await?;
    Ok(Done)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FromFavorite {
    favorite_id: String,
    name: Option<String>,
}

/// `POST /api/private-sticker-packs/:id/items/from-favorite`.
async fn add_favorite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    Body(body): Body<FromFavorite>,
) -> Result<(StatusCode, Json<PackItem>), Failed> {
    let favorite = body
        .favorite_id
        .parse()
        .map_err(|_| ErrorCode::StickerNotFound)?;
    let item = server
        .app
        .add_favorite_to_album(caller.id(), id, favorite, body.name)
        .await?;
    Ok((StatusCode::CREATED, Json(item)))
}

/// `POST /api/sticker-library/packs/:id/items`.
async fn add_album_item(
    State(server): State<Server>,
    Id(id): Id<PackId>,
    request: Request,
) -> Result<(StatusCode, Json<PackItem>), Failed> {
    let (user_id, upload) = read_sticker(&server, request).await?;
    let item = server.app.add_album_item(user_id, id, upload).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

/// `PATCH /api/sticker-library/packs/:id/items/:itemId`.
async fn rename_album_item(
    State(server): State<Server>,
    caller: Caller,
    Ids(id, item_id): Ids<PackId, PackItemId>,
    Body(body): Body<Name>,
) -> Result<Json<PackItem>, Failed> {
    let item = server
        .app
        .rename_album_item(caller.id(), id, item_id, body.name)
        .await?;
    Ok(Json(item))
}

/// `DELETE /api/sticker-library/packs/:id/items/:itemId`.
async fn remove_album_item(
    State(server): State<Server>,
    caller: Caller,
    Ids(id, item_id): Ids<PackId, PackItemId>,
) -> Result<Done, Failed> {
    server
        .app
        .remove_album_item(caller.id(), id, item_id)
        .await?;
    Ok(Done)
}

/// `GET /api/sticker-store/packs`.
async fn browse(
    State(server): State<Server>,
    Guest(user_id): Guest,
    Query(search): Query<PackSearch>,
) -> Result<Json<Vec<StorePack>>, Failed> {
    Ok(Json(server.app.browse_packs(user_id, search).await?))
}

/// `GET /api/sticker-store/packs/:id`.
async fn open_pack(
    State(server): State<Server>,
    Guest(user_id): Guest,
    Id(id): Id<PackId>,
) -> Result<Json<StorePack>, Failed> {
    Ok(Json(server.app.store_pack_for(user_id, id).await?))
}

/// `POST /api/sticker-store/packs/:id/install`.
async fn install(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Done, Failed> {
    server.app.install_pack(caller.id(), id).await?;
    Ok(Done)
}

/// `DELETE /api/sticker-store/packs/:id/install`.
async fn uninstall(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Done, Failed> {
    server.app.uninstall_pack(caller.id(), id).await?;
    Ok(Done)
}

/// `GET /api/sticker-store/my-packs`.
async fn installed(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<StorePack>>, Failed> {
    Ok(Json(server.app.installed_packs(caller.id()).await?))
}

/// `POST /api/sticker-packs`.
async fn create_pack(
    State(server): State<Server>,
    caller: Caller,
    Body(new): Body<NewPack>,
) -> Result<Json<PackDraft>, Failed> {
    Ok(Json(server.app.create_pack(caller.id(), new).await?))
}

/// `GET /api/sticker-packs/created`.
async fn created(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<StorePack>>, Failed> {
    Ok(Json(server.app.created_packs(caller.id()).await?))
}

/// `GET /api/sticker-packs/:id`.
async fn edit_pack(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Json<StorePack>, Failed> {
    Ok(Json(server.app.pack_to_edit(caller.id(), id).await?))
}

/// `PATCH /api/sticker-packs/:id`.
async fn change_pack(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    Body(change): Body<PackChange>,
) -> Result<Done, Failed> {
    server.app.change_pack(caller.id(), id, change).await?;
    Ok(Done)
}

/// `DELETE /api/sticker-packs/:id`.
async fn delete_pack(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Done, Failed> {
    server.app.delete_pack(caller.id(), id).await?;
    Ok(Done)
}

/// `POST /api/sticker-packs/:id/items`.
async fn add_pack_item(
    State(server): State<Server>,
    Id(id): Id<PackId>,
    request: Request,
) -> Result<Json<PackItem>, Failed> {
    let (user_id, upload) = read_sticker(&server, request).await?;
    Ok(Json(server.app.add_pack_item(user_id, id, upload).await?))
}

/// `DELETE /api/sticker-packs/:id/items/:itemId`.
async fn remove_pack_item(
    State(server): State<Server>,
    caller: Caller,
    Ids(id, item_id): Ids<PackId, PackItemId>,
) -> Result<Done, Failed> {
    server
        .app
        .remove_pack_item(caller.id(), id, item_id)
        .await?;
    Ok(Done)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Order {
    item_ids: Vec<PackItemId>,
}

/// `PUT /api/sticker-packs/:id/items/order`.
async fn order_items(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    Body(order): Body<Order>,
) -> Result<Done, Failed> {
    server
        .app
        .order_pack_items(caller.id(), id, order.item_ids)
        .await?;
    Ok(Done)
}

/// `POST /api/sticker-packs/:id/submit`.
async fn submit(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Json<NewStatus>, Failed> {
    Ok(Json(server.app.submit_pack(caller.id(), id).await?.into()))
}

/// `POST /api/sticker-packs/:id/new-version`.
async fn start_version(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Json<PackDraft>, Failed> {
    Ok(Json(server.app.start_pack_version(caller.id(), id).await?))
}

/// `GET /api/admin/sticker-packs`.
async fn all_packs(
    State(server): State<Server>,
    caller: Caller,
    Query(filter): Query<PackFilter>,
) -> Result<Json<Vec<StorePack>>, Failed> {
    Ok(Json(server.app.all_packs(caller.id(), filter).await?))
}

/// `GET /api/admin/sticker-packs/reviews`.
async fn reviews(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<StorePack>>, Failed> {
    Ok(Json(server.app.packs_to_review(caller.id()).await?))
}

/// `POST /api/admin/sticker-packs/:id/approve`.
async fn approve(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
) -> Result<Json<NewStatus>, Failed> {
    Ok(Json(server.app.approve_pack(caller.id(), id).await?.into()))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rejection {
    review_notes: Option<String>,
}

/// `POST /api/admin/sticker-packs/:id/reject`. The body can be left out.
async fn reject(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    body: Option<Json<Rejection>>,
) -> Result<Json<NewStatus>, Failed> {
    let notes = body.unwrap_or_default().0.review_notes;
    let status = server.app.reject_pack(caller.id(), id, notes).await?;
    Ok(Json(status.into()))
}

#[derive(Deserialize)]
struct WantedStatus {
    status: PackStatus,
}

/// `POST /api/admin/sticker-packs/:id/status`.
async fn set_status(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<PackId>,
    Body(wanted): Body<WantedStatus>,
) -> Result<Json<NewStatus>, Failed> {
    let status = server
        .app
        .set_pack_status(caller.id(), id, wanted.status)
        .await?;
    Ok(Json(status.into()))
}
