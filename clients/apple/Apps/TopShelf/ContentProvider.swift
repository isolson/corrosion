import CorrosionKit
import TVServices

final class ContentProvider: TVTopShelfContentProvider {
    override func loadTopShelfContent(completionHandler: @escaping ((any TVTopShelfContent)?) -> Void) {
        let posters = RecentlyAddedStore.load().compactMap { entry -> TVTopShelfSectionedItem? in
            guard let url = entry.posterURL else { return nil }
            let item = TVTopShelfSectionedItem(identifier: entry.id)
            item.title = entry.title
            item.imageShape = .poster
            item.setImageURL(url, for: .screenScale1x)
            item.setImageURL(url, for: .screenScale2x)
            item.displayAction = TVTopShelfAction(url: entry.detailURL)
            if entry.tab == .movies { item.playAction = TVTopShelfAction(url: entry.playURL) }
            return item
        }
        guard !posters.isEmpty else { return completionHandler(nil) }
        let section = TVTopShelfItemCollection(items: posters)
        section.title = "Recently Added"
        completionHandler(TVTopShelfSectionedContent(sections: [section]))
    }
}
