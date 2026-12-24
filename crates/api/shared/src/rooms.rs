/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/24 12:58:07.475314
+ Revised: 	2026/12/24 13:29:43.331884
*/

//! Room for large bodies: how many requests may hold megabytes at once, and for how long, so that
//! neither many callers nor slow ones can use up the service's memory (ADR-012). Bodies up to
//! [`SMALL`] need no room and are never refused for lack of it.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use axum::body::HttpBody;
use axum::extract::Request;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};
use tokio::time::timeout;

use crate::ApiError;

/// Up to this size a body of records comes and goes without taking room.
pub const SMALL: usize = 32 * 1024;
/// This many large uploads are read and stored at once.
pub const UPLOADS: usize = 2;
/// This many pages of records are read from the database at once; it has as many connections.
const READING: usize = 2;
/// This many large pages wait in memory for their readers at once.
pub const SENDING: usize = 4;
/// How long a request waits for room before it is told to come back.
pub const BRIEFLY: Duration = Duration::from_secs(5);

/// A body gets this long…
const LEAST_PATIENCE: Duration = Duration::from_secs(30);
/// …and a second more for each of these: a phone on a poor connection is faster than that.
const SLOWEST_BYTES_A_SECOND: u64 = 16 * 1024;
/// The largest body of any route. One that claims more, or doesn't say, gets no more time than it.
const LARGEST: u64 = 2 * 1024 * 1024;

/// How long `bytes` may take to come or go.
pub fn patience(bytes: Option<u64>) -> Duration {
    let bytes = bytes.unwrap_or(LARGEST).min(LARGEST);
    LEAST_PATIENCE + Duration::from_secs(bytes / SLOWEST_BYTES_A_SECOND)
}

/// `work`, or 503 `busy` when it takes longer than `limit`.
pub async fn within<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    timeout(limit, work)
        .await
        .unwrap_or_else(|_| Err(ApiError::busy()))
}

/// A page as the text to send, with the room it takes until it is sent.
pub struct Page {
    pub text: String,
    pub(crate) room: Option<OwnedSemaphorePermit>,
}

/// The room there is.
pub struct Rooms {
    uploads: Semaphore,
    reading: Semaphore,
    sending: Arc<Semaphore>,
}

impl Default for Rooms {
    fn default() -> Self {
        Self {
            uploads: Semaphore::new(UPLOADS),
            reading: Semaphore::new(READING),
            sending: Arc::new(Semaphore::new(SENDING)),
        }
    }
}

impl Rooms {
    /// Room for `request`'s body, to hold until it is answered; `None` for a small one.
    pub fn upload<'a>(
        &'a self,
        request: &Request,
    ) -> impl Future<Output = Result<Option<SemaphorePermit<'a>>, ApiError>> + use<'a> {
        let size = request.body().size_hint().upper();
        async move {
            if size.is_some_and(|size| size <= SMALL as u64) {
                return Ok(None);
            }
            within(BRIEFLY, taken(&self.uploads)).await.map(Some)
        }
    }

    /// The page `read` makes, and what else it answers. A large one takes a place for sending. With
    /// none free it is dropped and read again once there is one, so that readers who are slow to
    /// take their pages never keep others from small ones.
    pub async fn page<T, F>(
        &self,
        wait: Duration,
        read: impl Fn() -> F,
    ) -> Result<(Page, T), ApiError>
    where
        F: Future<Output = Result<(String, T), ApiError>>,
    {
        {
            let _reading = within(wait, taken(&self.reading)).await?;
            let (text, rest) = read().await?;
            if text.len() <= SMALL {
                return Ok((Page { text, room: None }, rest));
            }
            if let Ok(room) = self.sending.clone().try_acquire_owned() {
                let room = Some(room);
                return Ok((Page { text, room }, rest));
            }
        }
        let room = timeout(wait, self.sending.clone().acquire_owned()).await;
        let room = room
            .map_err(|_| ApiError::busy())?
            .map_err(ApiError::internal)?;
        let _reading = within(wait, taken(&self.reading)).await?;
        let (text, rest) = read().await?;
        let room = Some(room);
        Ok((Page { text, room }, rest))
    }
}

async fn taken(places: &Semaphore) -> Result<SemaphorePermit<'_>, ApiError> {
    places.acquire().await.map_err(ApiError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn request(body: Body) -> Request {
        Request::new(body)
    }

    /// A page of `size` bytes.
    async fn page(rooms: &Rooms, size: usize) -> Result<Page, ApiError> {
        let read = || async { Ok(("x".repeat(size), ())) };
        rooms.page(BRIEFLY, read).await.map(|(page, ())| page)
    }

    #[test]
    fn unit_patience_grows_with_the_size_and_a_claim_buys_no_more_than_the_largest_body() {
        assert_eq!(patience(Some(0)), Duration::from_secs(30));
        assert_eq!(patience(Some(1024 * 1024)), Duration::from_secs(94));
        assert_eq!(patience(None), Duration::from_secs(158));
        assert_eq!(patience(Some(u64::MAX)), patience(None));
    }

    #[tokio::test(start_paused = true)]
    async fn unit_work_past_its_time_answers_busy() {
        let never = std::future::pending::<Result<(), ApiError>>();
        assert_eq!(within(BRIEFLY, never).await, Err(ApiError::busy()));
    }

    #[tokio::test(start_paused = true)]
    async fn unit_only_large_uploads_wait_for_room() {
        let rooms = Rooms::default();
        let large = || request(Body::from("x".repeat(SMALL + 1)));
        let first = rooms.upload(&large()).await.unwrap();
        let second = rooms.upload(&large()).await.unwrap();
        assert!(first.is_some() && second.is_some());
        assert_eq!(rooms.upload(&large()).await.err(), Some(ApiError::busy()));
        let small = request(Body::from("x".repeat(SMALL)));
        assert!(rooms.upload(&small).await.unwrap().is_none());
        let later = async {
            tokio::time::sleep(BRIEFLY / 2).await;
            drop(first);
        };
        let ((), waited) = tokio::join!(later, async { rooms.upload(&large()).await.is_ok() });
        assert!(waited, "room that came free in time wasn't taken");
    }

    #[tokio::test(start_paused = true)]
    async fn unit_readers_of_large_pages_never_keep_others_from_small_ones() {
        let rooms = Rooms::default();
        let mut held = Vec::new();
        for _ in 0..SENDING {
            held.push(page(&rooms, SMALL + 1).await.unwrap());
        }
        let started = tokio::time::Instant::now();
        let waiting = async { page(&rooms, SMALL + 1).await.err() };
        let small = async {
            assert!(page(&rooms, SMALL).await.is_ok());
            started.elapsed()
        };
        let (refused, small) = tokio::join!(waiting, small);
        assert_eq!(refused, Some(ApiError::busy()));
        assert_eq!(small, Duration::ZERO);
        held.pop();
        assert!(page(&rooms, SMALL + 1).await.is_ok());
    }
}
