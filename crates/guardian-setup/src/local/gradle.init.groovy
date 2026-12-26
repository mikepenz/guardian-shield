def guardianServer = '@SERVER@'
// Host of a public repository: where it is below the server. Google's second address leads to the same repository.
def guardianPlaces = [@PLACES@]
def guardianMove = { repositories ->
    repositories.all { repository ->
        if (repository instanceof MavenArtifactRepository) {
            def url = repository.url
            def place = url.scheme in ['http', 'https'] && url.port == -1 ? guardianPlaces[url.host] : null
            if (place != null) {
                repository.url = guardianServer + '/' + place + url.rawPath
                if (guardianServer.startsWith('http:') && repository.hasProperty('allowInsecureProtocol')) {
                    repository.allowInsecureProtocol = true
                }
            }
        }
    }
}
// Plugins of the settings, and their repositories, are resolved while the settings are read.
gradle.beforeSettings { settings ->
    guardianMove(settings.buildscript.repositories)
    guardianMove(settings.pluginManagement.repositories)
    if (settings.hasProperty('dependencyResolutionManagement')) {
        guardianMove(settings.dependencyResolutionManagement.repositories)
    }
}
gradle.allprojects { project ->
    guardianMove(project.buildscript.repositories)
    guardianMove(project.repositories)
}
