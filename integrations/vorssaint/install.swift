import AppKit

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("Vorssaint: \(message)\n".utf8))
    exit(1)
}

let app = "com.vorssaint.utils"
let key = "commandBarLinks"
guard CommandLine.arguments.count == 2,
      FileManager.default.isExecutableFile(atPath: CommandLine.arguments[1]) else {
    fail("Expected the path to the installed cur executable.")
}
let path = CommandLine.arguments[1]
guard NSWorkspace.shared.urlForApplication(withBundleIdentifier: app) != nil else {
    fail("Install Vorssaint first, then rerun ./install.sh --vorssaint.")
}
guard let defaults = UserDefaults(suiteName: app), defaults.synchronize() else {
    fail("Could not read preferences.")
}

// Vorssaint 3.4.7 stores the entire shortcut list as JSON in one Data value.
let original = defaults.object(forKey: key)
guard let data = (original ?? Data("[]".utf8)) as? Data,
      var links = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] else {
    fail("Unrecognized shortcut data. No shortcuts changed.")
}
var installed = false
for link in links {
    guard let name = link["name"] as? String, let destination = link["destination"] as? String else {
        fail("Invalid shortcut. No shortcuts changed.")
    }
    if name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "cur" {
        guard link["kind"] as? String == "script", destination == path else {
            fail("Another shortcut already uses 'cur'. Rename it in Command Bar settings first.")
        }
        installed = true
    }
}
if installed {
    print("Vorssaint: cur is already registered.")
    exit(0)
}
guard links.count < 60 else { fail("The Command Bar has reached its 60-shortcut limit.") }
guard NSRunningApplication.runningApplications(withBundleIdentifier: app).isEmpty else {
    fail("Quit Vorssaint before adding a shortcut, then rerun ./install.sh --vorssaint.")
}

links.append([
    "id": UUID().uuidString, "name": "cur", "kind": "script", "destination": path,
    "runsWithoutArgument": false, "runsDirectly": false,
])
let updated = try JSONSerialization.data(withJSONObject: links)
guard defaults.synchronize(), defaults.data(forKey: key) == original as? Data else {
    fail("Shortcuts changed during installation. Try again.")
}
defaults.set(updated, forKey: key)
guard defaults.synchronize(), defaults.data(forKey: key) == updated else {
    fail("Could not verify the saved shortcut.")
}
print("Vorssaint: registered cur. Open the Command Bar and try 'cur 100 usd btc'.")
