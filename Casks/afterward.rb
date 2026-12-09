cask "afterward" do
  version "0.2.2"
  sha256 "518f1baba1c00fa703b03559137a12de7a6ed27c25422655a146ddbac9e34a7f"

  # NOTE: version 0.2.2 still ships the pre-rename binary (AI Keeper.app with an AIKeeper executable),
  # so the app/binary lines below and the zap block cover both names. Point them at Afterward.app from the
  # first release cut after this rename.

  url "https://github.com/chungquantin/glean/releases/download/v#{version}/AI-Keeper-#{version}.zip"
  name "Afterward"
  desc "Find and clean up what AI coding agents leave behind"
  homepage "https://after-ward.com"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :sonoma

  app "AI Keeper.app"
  # Puts the command-line tool and MCP server on your PATH as `afterward`.
  binary "#{appdir}/AI Keeper.app/Contents/MacOS/AIKeeper", target: "afterward"

  # Releases are not notarized yet, so clear the quarantine flag Homebrew sets on downloads.
  postflight_steps do
    run "/usr/bin/xattr", args: ["-cr", "{{appdir}}/AI Keeper.app"]
  end

  zap trash: [
    "~/Library/Application Support/AIKeeper",
    "~/Library/Caches/chungquantin.ai-keeper",
    "~/Library/Preferences/chungquantin.ai-keeper.plist",
    # Left behind by builds before the bundle ID changed.
    "~/Library/Caches/co.architect.ai-keeper",
    "~/Library/Preferences/co.architect.ai-keeper.plist",
  ]
end
