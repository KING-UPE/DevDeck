export default ({ BASE }) => ({
  file: '404.html',
  title: 'Page not found - DevDeck',
  description: 'There is no page at this address.',
  body: `
<section class="wrap alone">
  <h1>There is no page here</h1>
  <p class="lead">The address may have changed, or have a typing mistake in it.</p>
  <a class="btn btn-main" href="${BASE}">Go to the home page</a>
</section>`,
});
