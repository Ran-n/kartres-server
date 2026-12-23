/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:51.855584
+ Revised: 	2026/12/23 15:19:51.855584
*/

//! What the two pages say, in each of the app's languages.

use kartres_server_subscriptions::Language;

pub struct Text {
    pub title: &'static str,
    pub body: &'static str,
    pub back: &'static str,
}

/// It worked.
pub fn done_text(language: Language) -> Text {
    let (title, body) = match language {
        Language::Galician => (
            "Grazas, xa tes a subscrición",
            "O pago fíxose ben. A subscrición pode tardar uns segundos en aparecer na aplicación.",
        ),
        Language::English => (
            "Thank you, you’re subscribed",
            "The payment went through. The app may take a few seconds to show it.",
        ),
        Language::Spanish => (
            "Gracias, ya tienes la suscripción",
            "El pago se ha hecho correctamente. La aplicación puede tardar unos segundos en mostrarlo.",
        ),
        Language::Portuguese => (
            "A subscrição está ativa",
            "O pagamento foi feito com sucesso. A aplicação pode demorar uns segundos a mostrá-lo.",
        ),
        Language::French => (
            "Merci, votre abonnement est actif",
            "Le paiement a bien été effectué. L’application peut mettre quelques secondes à l’afficher.",
        ),
        Language::German => (
            "Danke, das Abo ist aktiv",
            "Die Zahlung hat geklappt. Es kann ein paar Sekunden dauern, bis die App es anzeigt.",
        ),
        Language::Esperanto => (
            "Dankon, vi nun abonas",
            "La pago sukcesis. Eble daŭros kelkajn sekundojn, ĝis la aplikaĵo montros tion.",
        ),
    };
    Text {
        title,
        body,
        back: back(language),
    }
}

/// They left without paying.
pub fn cancelled_text(language: Language) -> Text {
    let (title, body) = match language {
        Language::Galician => (
            "Non se cobrou nada",
            "Saíches antes de pagar. Podes subscribirte cando queiras desde a aplicación.",
        ),
        Language::English => (
            "Nothing was charged",
            "You left before paying. You can subscribe from the app whenever you like.",
        ),
        Language::Spanish => (
            "No se ha cobrado nada",
            "Has salido antes de pagar. Puedes suscribirte desde la aplicación cuando quieras.",
        ),
        Language::Portuguese => (
            "Nada foi cobrado",
            "Saiu antes de pagar. Pode subscrever a partir da aplicação quando quiser.",
        ),
        Language::French => (
            "Rien n’a été débité",
            "Vous avez quitté la page avant de payer. Vous pouvez vous abonner depuis l’application quand vous voulez.",
        ),
        Language::German => (
            "Es wurde nichts abgebucht",
            "Du hast die Seite vor dem Bezahlen verlassen. Du kannst das Abo jederzeit in der App abschließen.",
        ),
        Language::Esperanto => (
            "Nenio estis pagita",
            "Vi foriris antaŭ ol pagi. Vi povas aboni per la aplikaĵo, kiam ajn vi volas.",
        ),
    };
    Text {
        title,
        body,
        back: back(language),
    }
}

fn back(language: Language) -> &'static str {
    match language {
        Language::Galician => "Xa podes pechar esta páxina e volver a Kartres.",
        Language::English => "You can close this page and go back to Kartres.",
        Language::Spanish => "Ya puedes cerrar esta página y volver a Kartres.",
        Language::Portuguese => "Já pode fechar esta página e voltar ao Kartres.",
        Language::French => "Vous pouvez fermer cette page et revenir à Kartres.",
        Language::German => "Du kannst diese Seite schließen und zu Kartres zurückkehren.",
        Language::Esperanto => "Vi povas fermi ĉi tiun paĝon kaj reveni al Kartres.",
    }
}
