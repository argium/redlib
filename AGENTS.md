# Redlib repository instructions

## Testing

- **Unit tests:** Test focused behaviour in-process with local inputs. Prefer a unit test when it can catch the regression without exercising another component.
- **Integration tests:** Exercise a meaningful boundary, such as the running server, a subprocess or an HTTP client. Keep these tests offline. Use loopback and local fakes for Reddit and every other external service.
- **Live-service tests:** Classify any test that contacts real Reddit or another external service as a live-service test, including contact during application startup or teardown. Label it clearly and isolate it behind a dedicated, named opt-in target or profile. Keep it out of default local, CI and scheduled runs. Run it only when the user explicitly requests that live target or profile; a general request to run or verify tests is not permission. For Reddit, the opt-in profile is `cargo test-live-reddit`.

Ground fake Reddit responses in observed service behaviour or an authoritative contract for the endpoint and client path under test. Record the evidence and keep the relevant status, headers and body shape when sanitising fixtures. Label deliberately injected faults as synthetic. If the behaviour is unconfirmed, a fixture can test Redlib's handling of that input, but it does not establish that Reddit behaves that way.
