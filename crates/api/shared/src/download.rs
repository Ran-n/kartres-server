/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/24 12:58:07.558164
+ Revised: 	2026/12/24 13:29:42.979708
*/

//! Answers sent a little at a time by a task of their own. The task holds the text and its room, so
//! both are given back when the reader takes too long, not only when it hangs up.

use std::future::Future;

use axum::body::{Body, Bytes};
use futures_util::stream;
use tokio::sync::mpsc;

use crate::rooms::{Page, patience, within};
use crate::{ApiError, LOG};

/// The size of a piece. The HTTP library queues up to 16 of them for a reader that takes none.
const PIECE: usize = 8 * 1024;

enum Piece {
    Data(Bytes),
    /// The answer is whole. A channel that closes without it was cut.
    End,
}

/// Where a download's work puts what it has.
pub struct Reader(mpsc::Sender<Piece>);

impl Reader {
    /// Hands `page` over, and gives its room back. An error when the reader left or is too slow.
    pub async fn send(&self, page: Page) -> Result<(), ApiError> {
        let Page { text, room } = page;
        let sending = async {
            for piece in text.as_bytes().chunks(PIECE) {
                // A copy: a slice would keep the whole page for as long as the connection has it.
                self.put(Piece::Data(Bytes::copy_from_slice(piece))).await?;
            }
            Ok(())
        };
        let sent = within(patience(Some(text.len() as u64)), sending).await;
        drop(room);
        sent
    }

    /// Hands over text that takes no room.
    pub async fn send_small(&self, text: String) -> Result<(), ApiError> {
        self.send(Page { text, room: None }).await
    }

    async fn put(&self, piece: Piece) -> Result<(), ApiError> {
        self.0.send(piece).await.map_err(|_| ApiError::busy())
    }
}

/// A body of what `work` sends. If it ends in an error the connection is cut, so that half an
/// answer is never taken for a whole one.
pub fn download<F>(work: impl FnOnce(Reader) -> F) -> Body
where
    F: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let (pieces, arriving) = mpsc::channel(1);
    let end = pieces.clone();
    let work = work(Reader(pieces));
    tokio::spawn(async move {
        match work.await {
            // Nobody is left to tell when this fails.
            Ok(()) => drop(end.send(Piece::End).await),
            Err(error) => {
                tracing::warn!(target: LOG, code = error.code, "a download was cut short")
            }
        }
    });
    Body::from_stream(stream::unfold(Some(arriving), |arriving| async move {
        let mut arriving = arriving?;
        match arriving.recv().await {
            Some(Piece::Data(bytes)) => Some((Ok(bytes), Some(arriving))),
            Some(Piece::End) => None,
            None => Some((
                Err(std::io::Error::other("the download was cut short")),
                None,
            )),
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::{BRIEFLY, Rooms, SENDING, SMALL};
    use http_body_util::BodyExt;

    /// The body of one large page, and whether it was sent whole once the task ends.
    async fn large(rooms: &Rooms) -> Result<Body, ApiError> {
        let read = || async { Ok(("x".repeat(SMALL * 8), ())) };
        let (page, ()) = rooms.page(BRIEFLY, read).await?;
        Ok(download(
            move |reader| async move { reader.send(page).await },
        ))
    }

    #[tokio::test]
    async fn unit_what_is_sent_arrives_whole() {
        let body = large(&Rooms::default()).await.unwrap();
        let whole = body.collect().await.unwrap().to_bytes();
        assert_eq!(whole.len(), SMALL * 8);
    }

    #[tokio::test]
    async fn unit_work_that_fails_cuts_the_body() {
        let body = download(|reader| async move {
            reader.send_small("half".into()).await?;
            Err(ApiError::unavailable())
        });
        assert!(body.collect().await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn unit_a_reader_that_stops_loses_its_room_and_its_answer() {
        let rooms = Rooms::default();
        let mut stalled = Vec::new();
        for _ in 0..SENDING {
            stalled.push(large(&rooms).await.unwrap());
        }
        assert_eq!(large(&rooms).await.err(), Some(ApiError::busy()));
        tokio::time::sleep(patience(Some(SMALL as u64 * 8))).await;
        assert!(large(&rooms).await.is_ok());
        let late = stalled.pop().unwrap();
        assert!(late.collect().await.is_err(), "a cut answer looked whole");
    }
}
