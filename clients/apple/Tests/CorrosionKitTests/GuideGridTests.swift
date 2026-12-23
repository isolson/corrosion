import Foundation
import Testing
@testable import CorrosionKit

@Suite struct GuideGridTests {
    let start = Format.date("2026-12-21T21:00:00Z")!
    var end: Date { start.addingTimeInterval(2 * 3600) }

    func channel(_ id: String) -> Item {
        Fixtures.decode("{\"Id\":\"\(id)\",\"Name\":\"US: \(id)\",\"Type\":\"TvChannel\",\"Number\":\"1\"}")
    }

    func program(_ id: String, on channel: String, _ from: String, _ to: String) -> Item {
        Fixtures.decode("""
        {"Id":"\(id)","Name":"Show \(id)","Type":"Program","ChannelId":"\(channel)","StartDate":"2026-12-21T\(from):00Z","EndDate":"2026-12-21T\(to):00Z"}
        """)
    }

    @Test func slotStartRoundsDownToTheHalfHour() {
        #expect(GuideGrid.slotStart(Format.date("2026-12-21T21:17:42Z")!) == Format.date("2026-12-21T21:00:00Z"))
        #expect(GuideGrid.slotStart(Format.date("2026-12-21T21:45:00Z")!) == Format.date("2026-12-21T21:30:00Z"))
        #expect(GuideGrid.slots(from: start, count: 4).map { Format.rfc3339($0) }
            == ["2026-12-21T21:00:00Z", "2026-12-21T21:30:00Z", "2026-12-21T22:00:00Z", "2026-12-21T22:30:00Z"])
    }

    @Test func rowsClipToTheWindowAndFillGaps() throws {
        let programs = [
            program("a", on: "c1", "19:15", "22:15"), // started before the window
            program("b", on: "c1", "22:15", "22:30"),
            program("c", on: "c1", "22:45", "23:45"), // runs past the window, gap before it
            program("old", on: "c1", "18:00", "19:00"), // ended before the window
            program("x", on: "c2", "21:00", "21:30"),
            program("y", on: "c2", "21:20", "22:00"), // overlaps x; cut at x's end
        ]
        let rows = GuideGrid.rows(channels: [channel("c1"), channel("c2"), channel("c3")], programs: programs, from: start, to: end)
        #expect(rows.map(\.channel.id) == ["c1", "c2", "c3"])

        let c1 = rows[0].cells
        #expect(c1.map { $0.program?.id ?? "gap" } == ["a", "b", "gap", "c"])
        #expect(c1.map(\.minutes) == [75, 15, 15, 15])
        #expect(c1[0].continued && !c1[1].continued)

        let c2 = rows[1].cells
        #expect(c2.map { $0.program?.id ?? "gap" } == ["x", "y", "gap"])
        #expect(c2.map(\.minutes) == [30, 30, 60])

        let c3 = try #require(rows[2].cells.first)
        #expect(rows[2].cells.count == 1 && c3.program == nil && c3.minutes == 120, "a channel without data is one gap")

        for row in rows {
            #expect(row.displayName == row.channel.id, "displayName is precomputed with the country tag stripped")
            #expect(row.cells.first?.start == start && row.cells.last?.end == end, "every row covers the window")
            #expect(Set(row.cells.map(\.id)).count == row.cells.count, "cell ids are unique")
            for cell in row.cells {
                if cell.program != nil {
                    #expect(cell.programStart != nil && cell.programEnd != nil && cell.startLabel != nil)
                } else {
                    #expect(cell.programStart == nil && cell.programEnd == nil && cell.startLabel == nil)
                }
            }
        }
    }

    @Test func cellAtATimeAndAiringState() throws {
        let rows = GuideGrid.rows(channels: [channel("c1")], programs: [program("a", on: "c1", "19:15", "22:15")], from: start, to: end)
        let row = try #require(rows.first)
        #expect(GuideGrid.cell(in: row, at: start.addingTimeInterval(600))?.program?.id == "a")
        #expect(GuideGrid.cell(in: row, at: end.addingTimeInterval(600))?.program == nil, "past the window: the last cell")
        let a = try #require(row.cells.first)
        #expect(a.isAiring(at: Format.date("2026-12-21T22:00:00Z")!))
        #expect(!a.isAiring(at: Format.date("2026-12-21T22:20:00Z")!))
        #expect(row.cells.last?.isAiring(at: start) == false, "a gap never airs")
    }

    @Test func displayNameDropsTheCountryTag() {
        #expect(GuideGrid.displayName("US: ESPN") == "ESPN")
        #expect(GuideGrid.displayName("USA | Nick Jr") == "Nick Jr")
        #expect(GuideGrid.displayName("UK:BBC One") == "BBC One")
        #expect(GuideGrid.displayName("USA NICK JR") == "USA NICK JR")
        #expect(GuideGrid.displayName("Peacock 1:") == "Peacock 1:")
        #expect(GuideGrid.displayName("US: ") == "US:")
    }

    @Test func programsWindowPagesUntilTheTotal() async throws {
        let t = MockTransport()
        t.respond("GET", "/LiveTv/Programs", body: """
        {"Items":[{"Id":"p1","Name":"One","Type":"Program"},{"Id":"p2","Name":"Two","Type":"Program"}],"TotalRecordCount":3,"StartIndex":0}
        """)
        t.respond("GET", "/LiveTv/Programs", body: """
        {"Items":[{"Id":"p3","Name":"Three","Type":"Program"}],"TotalRecordCount":3,"StartIndex":2}
        """)
        let client = CorrosionClient.mock(t)
        let programs = try await client.programs(overlapping: start, until: end, pageSize: 2)
        #expect(programs.map(\.id) == ["p1", "p2", "p3"])
        let requests = t.requests("GET", "/LiveTv/Programs")
        #expect(requests.count == 2)
        #expect(requests.map { $0.query["StartIndex"] } == ["0", "2"])
        #expect(requests.first?.query["MinEndDate"] == "2026-12-21T21:00:00Z")
        #expect(requests.first?.query["MaxStartDate"] == "2026-12-21T23:00:00Z")
    }
}
