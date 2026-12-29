// Where the link in the "confirm your address" email lands.
export default ({ BASE }) => ({
  file: 'confirmed.html',
  title: 'Email confirmed - DevDeck',
  description: 'Your DevDeck account is ready.',
  body: `
<section class="wrap alone">
  <h1>Your email is confirmed</h1>
  <p class="lead">Go back to DevDeck and sign in. Do the same on your computer and in the Android app, and they find each other.</p>
  <a class="btn btn-plain" href="${BASE}help.html#phone">Connect a phone</a>
</section>`,
});
