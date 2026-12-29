// Finishes the Android project that `tauri android init` generates. That
// project is not kept in the repository, so what it needs is applied here,
// by the build script and by CI alike. Running it twice changes nothing.

import { cp, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const app = new URL('./src-tauri/gen/android/app/', import.meta.url);

async function edit(name, change) {
  const file = new URL(name, app);
  const before = await readFile(file, 'utf8');
  const after = change(before);
  if (after !== before) await writeFile(file, after);
  console.log(`${after === before ? 'already done' : 'changed'}: ${fileURLToPath(file)}`);
}

// A computer on the same Wi-Fi is reached over plain http, because nobody can
// have a certificate for 192.168.1.20. Android refuses that in a release build
// unless asked, so the app worked when tested and not when released.
await edit('build.gradle.kts', (s) => {
  const out = s.replace(/(manifestPlaceholders\["usesCleartextTraffic"\]\s*=\s*)"false"/g, '$1"true"');
  if (!/manifestPlaceholders\["usesCleartextTraffic"\]\s*=\s*"true"/.test(out)) throw new Error('build.gradle.kts has changed shape: cleartext traffic could not be allowed');
  return out;
});

// Until the page has drawn, Android shows its own white, which is a flash in
// the dark. The window takes the page's colour instead, and the web view lets
// it through. The two colours are --desk in src/app.css.
for (const [folder, colour] of [['values', '#f2f2f0'], ['values-night', '#0f0f10']]) {
  await edit(`src/main/res/${folder}/themes.xml`, (s) => {
    if (s.includes('android:windowBackground')) return s;
    const out = s.replace(/(<style name="Theme\.[^>]*>)/, `$1\n        <item name="android:windowBackground">${colour}</item>`);
    if (out === s) throw new Error(`${folder}/themes.xml has changed shape: the window colour could not be set`);
    return out;
  });
}
// The clock and the icons above the page are drawn dark or light once, when the
// app opens. A phone that turns dark in the evening needs them drawn again.
await edit('src/main/java/com/upendradasanayaka/devdeckremote/MainActivity.kt', (s) => {
  if (s.includes('onWebViewCreate')) return s;
  const imports = 'import android.content.res.Configuration\nimport android.graphics.Color\nimport android.os.Bundle\nimport android.webkit.WebView\n';
  const more = `
  override fun onWebViewCreate(webView: WebView) {
    webView.setBackgroundColor(Color.TRANSPARENT)
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    enableEdgeToEdge()
  }
}
`;
  const out = s.replace(/import android\.os\.Bundle\r?\n/, imports).replace(/\}\s*$/, more);
  if (!out.includes(imports) || !out.endsWith(more) || !out.includes('import androidx.activity.enableEdgeToEdge')) throw new Error('MainActivity.kt has changed shape: the window could not be set up');
  return out;
});

// A release is signed with the key described in keystore.properties. Without
// this the file is ignored, and the release is unsigned and cannot be installed.
await edit('build.gradle.kts', (s) => {
  if (s.includes('keystore.properties')) return s;
  const key = `    val key = Properties().apply {
        val file = rootProject.file("keystore.properties")
        if (file.exists()) file.inputStream().use { load(it) }
    }
    if (!key.isEmpty) {
        signingConfigs {
            create("release") {
                storeFile = file(key.getProperty("storeFile"))
                storePassword = key.getProperty("storePassword")
                keyAlias = key.getProperty("keyAlias")
                keyPassword = key.getProperty("password")
            }
        }
    }
`;
  const out = s
    .replace(/( {4}buildTypes \{\r?\n)/, `${key}$1`)
    .replace(/(getByName\("release"\) \{\r?\n)/, '$1            signingConfig = signingConfigs.findByName("release")\n');
  if (!out.includes(key) || !out.includes('signingConfigs.findByName')) throw new Error('build.gradle.kts has changed shape: the release could not be signed');
  return out;
});

// `tauri android init` leaves Tauri's own logo in the project.
await cp(new URL('./src-tauri/icons/android/', import.meta.url), new URL('src/main/res/', app), { recursive: true });
console.log("in place: DevDeck's icon");
