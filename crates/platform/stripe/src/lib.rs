/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.349829
+ Revised: 	2026/12/23 16:36:01.195591
*/

//! Stripe's API over HTTPS: [`Payments`] for the subscription's one price. Requests are
//! form-encoded, name the API version they were written for, and give up after a few seconds.
//! Nothing about a person goes to Stripe but the account's number; Checkout asks for the rest.

mod answers;
mod http;

use kartres_server_accounts::AccountId;
use kartres_server_subscriptions::{
    Checkout, CustomerId, Language, Offer, PaymentError, PaymentFuture, Payments, StripeState,
};

pub use http::{API, SecretKey, VERSION};
use http::{Call, Http, Method};

/// The most one list answer holds; no customer here comes near it.
const PAGE: &str = "100";

/// How to reach Stripe and what to sell.
#[derive(Clone, Debug)]
pub struct StripeSettings {
    pub key: SecretKey,
    /// The id of the recurring price (`price_…`).
    pub price: String,
    /// This service's public address, without a slash at the end: people come back to it.
    pub public_url: String,
    /// Stripe's address; [`API`] outside tests.
    pub api: String,
    /// How long one request may take.
    pub timeout: std::time::Duration,
}

/// Stripe, for one price.
pub struct Stripe {
    http: Http,
    price: String,
    public_url: String,
}

impl Stripe {
    pub fn new(settings: StripeSettings) -> Result<Self, String> {
        Ok(Self {
            http: Http::new(settings.key, settings.api, settings.timeout)?,
            price: settings.price,
            public_url: settings.public_url,
        })
    }

    async fn list(&self, customer: &CustomerId) -> Result<Vec<StripeState>, PaymentError> {
        let call = Call::new(Method::GET, "/v1/subscriptions", "list subscriptions")
            .with("customer", &customer.0)
            .with("status", "all")
            .with("limit", PAGE);
        answers::subscriptions(self.http.send(call).await?)
    }

    fn page(&self, name: &str, language: Language) -> String {
        format!(
            "{}/subscription/{name}?lang={}",
            self.public_url,
            language.code()
        )
    }
}

impl Payments for Stripe {
    fn offer(&self) -> PaymentFuture<'_, Option<Offer>> {
        Box::pin(async move {
            let path = format!("/v1/prices/{}", self.price);
            let answer = self
                .http
                .send(Call::new(Method::GET, path, "read the price").naming_price())
                .await?;
            answers::offer(answer)
        })
    }

    fn create_customer(&self, account: AccountId) -> PaymentFuture<'_, CustomerId> {
        Box::pin(async move {
            let call = Call::new(Method::POST, "/v1/customers", "create a customer")
                .with("metadata[account]", account.0);
            answers::text(&self.http.send(call).await?, "id").map(CustomerId)
        })
    }

    fn subscriptions<'a>(
        &'a self,
        customer: &'a CustomerId,
    ) -> PaymentFuture<'a, Vec<StripeState>> {
        Box::pin(self.list(customer))
    }

    fn close_checkouts<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, ()> {
        Box::pin(async move {
            let call = Call::new(Method::GET, "/v1/checkout/sessions", "list checkouts")
                .with("customer", &customer.0)
                .with("status", "open")
                .with("limit", PAGE);
            for id in answers::ids(&self.http.send(call).await?)? {
                let path = format!("/v1/checkout/sessions/{id}/expire");
                self.http
                    .send(Call::new(Method::POST, path, "close a checkout"))
                    .await?;
            }
            Ok(())
        })
    }

    fn checkout<'a>(&'a self, checkout: Checkout<'a>) -> PaymentFuture<'a, String> {
        Box::pin(async move {
            let account = checkout.account.0;
            let call = Call::new(Method::POST, "/v1/checkout/sessions", "create a checkout")
                .naming_price()
                .with("mode", "subscription")
                .with("customer", &checkout.customer.0)
                .with("client_reference_id", account)
                .with("metadata[account]", account)
                .with("subscription_data[metadata][account]", account)
                .with("line_items[0][price]", &self.price)
                .with("line_items[0][quantity]", 1)
                .with("locale", locale(checkout.language))
                .with("success_url", self.page("done", checkout.language))
                .with("cancel_url", self.page("cancelled", checkout.language));
            answers::text(&self.http.send(call).await?, "url")
        })
    }

    fn portal<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, String> {
        Box::pin(async move {
            let call = Call::new(
                Method::POST,
                "/v1/billing_portal/sessions",
                "open the portal",
            )
            .with("customer", &customer.0);
            answers::text(&self.http.send(call).await?, "url")
        })
    }

    fn close<'a>(&'a self, customer: &'a CustomerId) -> PaymentFuture<'a, ()> {
        Box::pin(async move {
            for state in gone_is_done(self.list(customer).await)?.unwrap_or_default() {
                if state.has_ended() {
                    continue;
                }
                let path = format!("/v1/subscriptions/{}", state.id);
                let cancel = Call::new(Method::DELETE, path, "cancel a subscription");
                gone_is_done(self.http.send(cancel).await)?;
            }
            // Deleting the customer also ends its open checkout pages: nobody can pay for an
            // account that no longer exists.
            let path = format!("/v1/customers/{}", customer.0);
            let delete = Call::new(Method::DELETE, path, "delete a customer");
            gone_is_done(self.http.send(delete).await).map(|_| ())
        })
    }
}

/// Something Stripe no longer has is what a closing wants.
fn gone_is_done<T>(result: Result<T, PaymentError>) -> Result<Option<T>, PaymentError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(PaymentError::UnknownCustomer) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Checkout's name for a language. It has no Galician or Esperanto; `auto` then follows the browser.
fn locale(language: Language) -> &'static str {
    match language {
        Language::Galician | Language::Esperanto => "auto",
        other => other.code(),
    }
}
