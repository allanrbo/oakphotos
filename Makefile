APP = target/release/OakPhotos.app

.PHONY: package
package:
	cargo build --release --locked
	mkdir -p $(APP)/Contents/MacOS
	cp target/release/oakphotos $(APP)/Contents/MacOS/oakphotos
	printf '%s\n' \
		'<plist version="1.0"><dict>' \
		'<key>CFBundleExecutable</key><string>oakphotos</string>' \
		'<key>CFBundleIdentifier</key><string>com.allan.oakphotos</string>' \
		'<key>CFBundleName</key><string>OakPhotos</string>' \
		'<key>CFBundlePackageType</key><string>APPL</string>' \
		'<key>CFBundleVersion</key><string>0.1.0</string>' \
		'</dict></plist>' > $(APP)/Contents/Info.plist
	codesign --force --sign - $(APP)
