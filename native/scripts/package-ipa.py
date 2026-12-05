"""Package an actual Xcode-built device .app; never generate a fake IPA."""
import pathlib
import plistlib
import stat
import sys
import zipfile

app, output = map(pathlib.Path, sys.argv[1:])
with (app / 'Info.plist').open('rb') as source:
    info = plistlib.load(source)
binary = app / info['CFBundleExecutable']
assert info.get('CFBundleSupportedPlatforms') == ['iPhoneOS'], 'A device build is required'
assert binary.is_file() and binary.stat().st_size > 0, 'Missing app executable'
output.parent.mkdir(parents=True, exist_ok=True)
with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED) as archive:
    for file in sorted(app.rglob('*')):
        if file.is_file():
            name = 'Payload/' + app.name + '/' + file.relative_to(app).as_posix()
            entry = zipfile.ZipInfo.from_file(file, name)
            if file == binary:
                entry.external_attr = (stat.S_IFREG | 0o755) << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(entry, file.read_bytes())
print(output)
